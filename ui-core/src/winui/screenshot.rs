//! Debug-only in-process screenshot capture using WinUI's `RenderTargetBitmap`.
//!
//! Triggered only when `REACTIVE_WINUI_SCREENSHOT=<output.png>` is set in the
//! environment. Captures the rendered XAML visual tree directly from WinUI's
//! compositor (working reliably even in headless / disconnected Windows
//! sessions where GDI `BitBlt` and `PrintWindow` cannot read DirectComposition).

use naui_winui3::Microsoft::UI::Dispatching::{DispatcherQueue, DispatcherQueueHandler};
use naui_winui3::Microsoft::UI::Xaml::{UIElement, Window as XamlWindow};
use std::ffi::c_void;
use std::path::PathBuf;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapEncoder, BitmapPixelFormat};
use windows::Storage::Streams::{DataReader, IBuffer, InMemoryRandomAccessStream};
use windows::Win32::System::WinRT::RoActivateInstance;
use windows_core::{GUID, HRESULT, IInspectable, IInspectable_Vtbl, Interface, Type};
use windows_future::{
    AsyncActionCompletedHandler, AsyncOperationCompletedHandler, IAsyncAction, IAsyncOperation,
};

#[repr(C)]
struct IRenderTargetBitmapVtbl {
    base: IInspectable_Vtbl,
    pixel_width: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
    pixel_height: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
    render_async: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT,
    render_to_size_async:
        unsafe extern "system" fn(*mut c_void, *mut c_void, i32, i32, *mut *mut c_void) -> HRESULT,
    get_pixels_async: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}

fn find_render_target_bitmap_iface(obj: &IInspectable) -> windows_core::Result<*mut c_void> {
    let mut count = 0u32;
    let mut iids: *mut GUID = std::ptr::null_mut();
    unsafe {
        (Interface::vtable(obj).GetIids)(obj.as_raw(), &mut count, &mut iids).ok()?;
        let slice = std::slice::from_raw_parts(iids, count as usize);
        // The first IID on RenderTargetBitmap is its default interface
        // `Microsoft.UI.Xaml.Media.Imaging.IRenderTargetBitmap`.
        let iid = *slice
            .first()
            .ok_or_else(|| windows_core::Error::from_hresult(HRESULT(-2147467262)))?;
        let mut out: *mut c_void = std::ptr::null_mut();
        obj.query(&iid, &mut out).ok()?;
        Ok(out)
    }
}

pub(crate) fn maybe_schedule(window: &XamlWindow, root: &UIElement) {
    let Ok(path) = std::env::var("REACTIVE_WINUI_SCREENSHOT") else {
        return;
    };
    let path = PathBuf::from(path);
    let Ok(dispatcher) = DispatcherQueue::GetForCurrentThread() else {
        return;
    };

    let delay_ms: u64 = std::env::var("REACTIVE_WINUI_SCREENSHOT_DELAY_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(800);

    // Hold COM pointers on the UI thread via a thread-local slot so the
    // background timer thread only sends a slot index back to DispatcherQueue.
    let window = window.clone();
    let root = root.clone();
    let slot_id = store_capture_target(window, root, path);

    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(delay_ms));
        let handler = DispatcherQueueHandler::new(move || {
            if let Some((window, root, path)) = take_capture_target(slot_id) {
                if let Err(err) = start_capture(window, root, path) {
                    tracing::error!(?err, "WinUI screenshot capture failed");
                }
            }
            Ok(())
        });
        let _ = dispatcher.TryEnqueue(&handler);
    });
}

type CaptureTarget = (XamlWindow, UIElement, PathBuf);

thread_local! {
    static TARGETS: std::cell::RefCell<Vec<Option<CaptureTarget>>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

fn store_capture_target(window: XamlWindow, root: UIElement, path: PathBuf) -> usize {
    TARGETS.with(|t| {
        let mut t = t.borrow_mut();
        t.push(Some((window, root, path)));
        t.len() - 1
    })
}

fn take_capture_target(id: usize) -> Option<CaptureTarget> {
    TARGETS.with(|t| t.borrow_mut().get_mut(id).and_then(Option::take))
}

fn start_capture(window: XamlWindow, root: UIElement, path: PathBuf) -> windows_core::Result<()> {
    let class_name = super::hstring("Microsoft.UI.Xaml.Media.Imaging.RenderTargetBitmap");
    let obj = unsafe { RoActivateInstance(&class_name)? };
    let rtb_raw = find_render_target_bitmap_iface(&obj)?;
    let rtb_addr = rtb_raw as usize;

    let render_op: IAsyncAction = unsafe {
        let vtbl = &*(*(rtb_raw as *const *const IRenderTargetBitmapVtbl));
        let mut op_raw: *mut c_void = std::ptr::null_mut();
        (vtbl.render_async)(rtb_raw, root.as_raw(), &mut op_raw).ok()?;
        IAsyncAction::from_abi(op_raw)?
    };

    // Keep `obj` alive until the async chain completes by holding it in a
    // thread-local slot.
    let state_id = store_rtb(obj, window, path);

    let completed = AsyncActionCompletedHandler::new(move |_, _| {
        let _ = on_render_completed(rtb_addr as *mut c_void, state_id);
        Ok(())
    });
    render_op.SetCompleted(&completed)?;
    Ok(())
}

type RtbState = (IInspectable, XamlWindow, PathBuf);

thread_local! {
    static RTB_STATES: std::cell::RefCell<Vec<Option<RtbState>>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

fn store_rtb(obj: IInspectable, window: XamlWindow, path: PathBuf) -> usize {
    RTB_STATES.with(|s| {
        let mut s = s.borrow_mut();
        s.push(Some((obj, window, path)));
        s.len() - 1
    })
}

fn take_rtb(id: usize) -> Option<RtbState> {
    RTB_STATES.with(|s| s.borrow_mut().get_mut(id).and_then(Option::take))
}

fn on_render_completed(rtb_raw: *mut c_void, state_id: usize) -> windows_core::Result<()> {
    let (width, height, pixels_op) = unsafe {
        let vtbl = &*(*(rtb_raw as *const *const IRenderTargetBitmapVtbl));
        let mut w = 0i32;
        let mut h = 0i32;
        (vtbl.pixel_width)(rtb_raw, &mut w).ok()?;
        (vtbl.pixel_height)(rtb_raw, &mut h).ok()?;
        let mut op_raw: *mut c_void = std::ptr::null_mut();
        (vtbl.get_pixels_async)(rtb_raw, &mut op_raw).ok()?;
        (w, h, IAsyncOperation::<IBuffer>::from_abi(op_raw)?)
    };

    let completed = AsyncOperationCompletedHandler::new(
        move |op: windows_core::Ref<'_, IAsyncOperation<IBuffer>>, _| {
            if let Some((_obj, window, path)) = take_rtb(state_id) {
                if let Some(op) = op.as_ref() {
                    if let Ok(buf) = op.GetResults() {
                        if let Err(err) = save_bgra_png(&buf, width as u32, height as u32, &path) {
                            tracing::error!(?err, "failed to save WinUI screenshot PNG");
                        } else {
                            tracing::info!(?path, width, height, "saved WinUI screenshot");
                        }
                    }
                }
                let _ = window.Close();
            }
            Ok(())
        },
    );
    pixels_op.SetCompleted(&completed)?;
    Ok(())
}

fn save_bgra_png(
    buffer: &IBuffer,
    width: u32,
    height: u32,
    path: &PathBuf,
) -> windows_core::Result<()> {
    let len = buffer.Length()? as usize;
    let reader = DataReader::FromBuffer(buffer)?;
    let mut pixels = vec![0u8; len];
    reader.ReadBytes(&mut pixels)?;

    let stream = InMemoryRandomAccessStream::new()?;
    let encoder = BitmapEncoder::CreateAsync(BitmapEncoder::PngEncoderId()?, &stream)?.join()?;
    encoder.SetPixelData(
        BitmapPixelFormat::Bgra8,
        BitmapAlphaMode::Premultiplied,
        width,
        height,
        96.0,
        96.0,
        &pixels,
    )?;
    encoder.FlushAsync()?.join()?;

    let size = stream.Size()? as usize;
    stream.Seek(0)?;
    let input = stream.GetInputStreamAt(0)?;
    let out_reader = DataReader::CreateDataReader(&input)?;
    out_reader.LoadAsync(size as u32)?.join()?;
    let mut png_bytes = vec![0u8; size];
    out_reader.ReadBytes(&mut png_bytes)?;

    if let Err(err) = std::fs::write(path, &png_bytes) {
        tracing::error!(?err, ?path, "failed to write screenshot file");
    }
    Ok(())
}
