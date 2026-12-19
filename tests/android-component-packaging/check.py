#!/usr/bin/env python3
"""Build and check the Android component fixture through Kale's Gradle plugin."""

import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import time
from xml.etree import ElementTree
from zipfile import ZipFile


FIXTURE = Path(__file__).resolve().parent
REPO = FIXTURE.parents[1]
WRAPPER = REPO / "cargo-kale/templates/android/gradlew"
GROUP = "io.cloudwalkerlabs.kale.packaging.fixture"
APP_ID = "io.cloudwalkerlabs.kale.packaging.testapp"
VIEW_CLASS = "Lio/cloudwalkerlabs/kale/packaging/fixture/ProbeView;"
JNI_SYMBOL = "Java_io_cloudwalkerlabs_kale_packaging_fixture_ProbeView_nativeValue"
TAG = "AAR resource + Rust JNI"


def run(*command, env=None, capture=False):
    return subprocess.run(
        command,
        cwd=REPO,
        env=env,
        check=True,
        stdout=subprocess.PIPE if capture else None,
        text=True,
    ).stdout


def aapt2():
    sdk = os.environ.get("ANDROID_HOME") or os.environ.get("ANDROID_SDK_ROOT")
    if not sdk:
        raise SystemExit("Set ANDROID_HOME or ANDROID_SDK_ROOT to the Android SDK.")
    tools = Path(sdk) / "build-tools"
    versions = [
        version for version in tools.iterdir()
        if re.fullmatch(r"[0-9.]+", version.name) and (version / "aapt2").is_file()
    ]
    if not versions:
        raise SystemExit(f"No stable Android build-tools with aapt2 found in {tools}.")
    return max(versions, key=lambda path: tuple(map(int, path.name.split(".")))) / "aapt2"


def verify_apk(apk, present, aapt):
    with ZipFile(apk) as archive:
        dex = (
            archive.read(name) for name in archive.namelist()
            if re.fullmatch(r"classes\d*\.dex", name)
        )
        has_view = any(VIEW_CLASS.encode() in data for data in dex)
        library = archive.read("lib/arm64-v8a/libkale_android_packaging_probe.so")
        has_callback = JNI_SYMBOL.encode() in library

    manifest = run(aapt, "dump", "xmltree", apk, "--file", "AndroidManifest.xml", capture=True)
    resources = run(aapt, "dump", "resources", apk, capture=True)
    checks = {
        "DEX view": has_view,
        "JNI symbol": has_callback,
        "manifest entry": f"{GROUP}.PRESENT" in manifest,
        "AAR string resource": "kale_packaging_probe_count" in resources,
    }
    if any(value != present for value in checks.values()):
        raise RuntimeError(f"{apk.name}: expected companion present={present}, got {checks}")
    print(f"Verified {apk.name} (companion present={present})", flush=True)


def smoke_test(serial, apk):
    def adb(*arguments, capture=False):
        return run("adb", "-s", serial, *arguments, capture=capture)

    def screen():
        adb("shell", "uiautomator", "dump", "/data/local/tmp/kale-packaging-fixture.xml", capture=True)
        dump = adb("shell", "cat", "/data/local/tmp/kale-packaging-fixture.xml", capture=True)
        return {node.get("text", "").casefold(): node for node in ElementTree.fromstring(dump).iter("node")}

    def wait_for(label, expected=True):
        deadline = time.monotonic() + 25
        while time.monotonic() < deadline:
            node = screen().get(label.casefold())
            if (node is not None) == expected:
                return node
            time.sleep(0.25)
        raise RuntimeError(f"Expected visible={expected} for {label!r} in {apk.name}")

    def tap(label):
        node = wait_for(label)
        left, top, right, bottom = map(int, re.findall(r"\d+", node.attrib["bounds"]))
        adb("shell", "input", "tap", str((left + right) // 2), str((top + bottom) // 2))

    adb("install", "-r", apk)
    try:
        adb("shell", "am", "start", "-S", "-W", "-n", f"{APP_ID}/io.cloudwalkerlabs.kale.KaleActivity")
        wait_for(f"{TAG}: 42", expected=False)
        tap("Toggle companion")
        tap(f"{TAG}: 42")
        wait_for(f"{TAG}: 43")
        tap("Toggle companion")
        wait_for(f"{TAG}: 43", expected=False)
        tap("Toggle companion")
        wait_for(f"{TAG}: 42")
        print(f"Verified dynamic mount, JNI callback, disposal and remount in {apk.name}", flush=True)
    finally:
        adb("uninstall", APP_ID)


def append(path, contents):
    with path.open("a", encoding="utf-8") as file:
        file.write(contents)


def configure_native_project(project, repository, *, release=False):
    append(
        project / "settings.gradle.kts",
        f"""
dependencyResolutionManagement.repositories.maven {{
    url = uri({json.dumps(repository.as_uri())})
    content {{ includeGroup("{GROUP}") }}
}}
""",
    )
    if release:
        append(
            project / "build.gradle.kts",
            """
android {
    buildTypes.getByName("release") {
        isMinifyEnabled = true
        signingConfig = signingConfigs.getByName("debug")
    }
}
""",
        )


def assemble(project, variant, env):
    run(project / "gradlew", "-p", project, "-Pkale.abis=arm64-v8a", f"assemble{variant}", env=env)
    (apk,) = (project / "build/outputs/apk" / variant.lower()).glob("*.apk")
    return apk


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--serial", help="also run UI smoke tests on this disposable arm64 adb device")
    serial = parser.parse_args().serial
    aapt = aapt2()
    run("cargo", "build", "--locked", "-p", "cargo-kale")
    metadata = json.loads(run("cargo", "metadata", "--format-version", "1", "--no-deps", capture=True))
    cli = Path(metadata["target_directory"]) / "debug/cargo-kale"
    env = {**os.environ, "KALE_NATIVE_DEPENDENCIES_HELPER": str(cli)}

    with tempfile.TemporaryDirectory(prefix="kale-android-packaging-") as directory:
        stage = Path(directory)
        for name in ("app", "widget", "companion"):
            shutil.copytree(FIXTURE / name, stage / name)
        shutil.copyfile(REPO / "Cargo.lock", stage / "Cargo.lock")
        (stage / "Cargo.toml").write_text(
            '[workspace]\nresolver = "2"\nmembers = ["app", "widget"]\n'
            f'[workspace.dependencies]\nkale = {{ path = {json.dumps(str(REPO / "kale"))} }}\n',
            encoding="utf-8",
        )

        app = stage / "app/Cargo.toml"
        run(WRAPPER, "-p", stage / "companion", "publish")
        run(cli, "kale", "generate", "android", "--manifest-path", app)
        generated = stage / "app/gen/android"
        configure_native_project(generated, stage / "repository")
        debug = assemble(generated, "Debug", env)
        verify_apk(debug, True, aapt)
        if serial:
            smoke_test(serial, debug)

        append(generated / "build.gradle.kts", "\nkale { cargoDefaultFeatures.set(false) }\n")
        verify_apk(assemble(generated, "Debug", env), False, aapt)

        run(cli, "kale", "eject", "android", "--manifest-path", app)
        ejected = stage / "app/android"
        configure_native_project(ejected, stage / "repository", release=True)
        release = assemble(ejected, "Release", env)
        verify_apk(release, True, aapt)
        if serial:
            smoke_test(serial, release)


if __name__ == "__main__":
    main()
