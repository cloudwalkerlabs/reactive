import UIKit

private typealias ProbeAction = @convention(c) (Int32) -> Int32

@MainActor
private final class ProbeButton: UIButton {
    private let callback: ProbeAction
    private var clicks: Int32 = 0

    init(callback: @escaping ProbeAction) {
        self.callback = callback
        super.init(frame: .zero)
        updateTitle()
        addAction(UIAction { [weak self] _ in
            guard let self, self.clicks < Int32.max else { return }
            self.clicks += 1
            self.updateTitle()
        }, for: .touchUpInside)
    }

    required init?(coder: NSCoder) {
        fatalError("ProbeButton must be created through the Swift factory")
    }

    private func updateTitle() {
        let label = Bundle.module.localizedString(forKey: "probe-title", value: nil, table: nil)
        setTitle("\(label): \(callback(clicks))", for: .normal)
        setTitleColor(.systemBlue, for: .normal)
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        guard window != nil,
              ProcessInfo.processInfo.environment["KALE_PROBE_SELF_TEST"] == "1" else { return }
        let initial = title(for: .normal) ?? ""
        sendActions(for: .touchUpInside)
        let pressed = title(for: .normal) ?? ""
        let documents = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
        try? "\(initial)\n\(pressed)\n".write(
            to: documents.appendingPathComponent("probe-result.txt"), atomically: true, encoding: .utf8
        )
    }
}

@_cdecl("kale_probe_create_button")
@MainActor
public func kaleProbeCreateButton(_ callback: @escaping @convention(c) (Int32) -> Int32) -> UnsafeMutableRawPointer {
    Unmanaged.passRetained(ProbeButton(callback: callback)).toOpaque()
}
