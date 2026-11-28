use super::*;
use windows::{
    Foundation::TypedEventHandler,
    Graphics::{
        Capture::*,
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
    },
    Win32::{
        Foundation::*,
        Graphics::{
            Direct3D::*,
            Direct3D11::*,
            Dxgi::{Common::*, IDXGIDevice},
            Gdi::*,
        },
        System::WinRT::{Direct3D11::*, Graphics::Capture::IGraphicsCaptureItemInterop, *},
    },
    core::{Interface, factory},
};

pub(crate) struct Apartment;
impl Apartment {
    pub fn new() -> Result<Self, Error> {
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED)?;
        }
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe {
            RoUninitialize();
        }
    }
}

pub fn monitors() -> Result<Vec<Monitor>, Error> {
    unsafe extern "system" fn callback(
        h: HMONITOR,
        _: HDC,
        _: *mut RECT,
        data: LPARAM,
    ) -> windows::core::BOOL {
        // SAFETY: EnumDisplayMonitors invokes this synchronously with our live Vec.
        let result = unsafe { &mut *(data.0 as *mut Vec<Monitor>) };
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if unsafe { GetMonitorInfoW(h, &mut info as *mut _ as *mut MONITORINFO) }.as_bool() {
            let r = info.monitorInfo.rcMonitor;
            let len = info
                .szDevice
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(info.szDevice.len());
            result.push(Monitor {
                name: String::from_utf16_lossy(&info.szDevice[..len]),
                region: Region {
                    x: r.left,
                    y: r.top,
                    width: (r.right - r.left) as u32,
                    height: (r.bottom - r.top) as u32,
                },
                handle: h.0 as isize,
            });
        }
        true.into()
    }
    let mut result: Vec<Monitor> = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(callback),
            LPARAM(&mut result as *mut _ as isize),
        )
        .ok()?;
    }
    if result.is_empty() {
        return Err(Error::Region("No active monitors".into()));
    }
    Ok(result)
}

pub struct Backend {
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    context: ID3D11DeviceContext,
    staging: ID3D11Texture2D,
    region: Region,
    offset: (u32, u32),
    size: (i32, i32),
    ready: Arc<AtomicBool>,
    event: i64,
    item: GraphicsCaptureItem,
    closed: Arc<AtomicBool>,
    closed_event: i64,
    _device: ID3D11Device,
    _winrt_device: IDirect3DDevice,
}
impl Backend {
    pub fn new(m: &Monitor, r: &Region) -> Result<Self, Error> {
        if !GraphicsCaptureSession::IsSupported()? {
            return Err(Error::Worker(
                "Windows Graphics Capture is not supported by this system".into(),
            ));
        }
        let mut device = None;
        let mut context = None;
        // SAFETY: valid output pointers; COM objects remain local to this worker.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
        }
        let device = device.ok_or_else(|| Error::Worker("D3D11 returned no device".into()))?;
        let context = context.ok_or_else(|| Error::Worker("D3D11 returned no context".into()))?;
        let protection: ID3D11Multithread = context.cast()?;
        // WGC uses the same device from its own internal frame thread.
        unsafe {
            let _ = protection.SetMultithreadProtected(true);
        }
        let dxgi: IDXGIDevice = device.cast()?;
        let winrt: IDirect3DDevice =
            unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi)? }.cast()?;
        let interop: IGraphicsCaptureItemInterop =
            factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item: GraphicsCaptureItem =
            unsafe { interop.CreateForMonitor(HMONITOR(m.handle as *mut _))? };
        let size = item.Size()?;
        let closed = Arc::new(AtomicBool::new(false));
        let signal_closed = closed.clone();
        let closed_event = item.Closed(&TypedEventHandler::new(move |_, _| {
            signal_closed.store(true, Ordering::Release);
            Ok(())
        }))?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &winrt,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            size,
        )?;
        let ready = Arc::new(AtomicBool::new(false));
        let signal = ready.clone();
        let event = pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
            signal.store(true, Ordering::Release);
            Ok(())
        }))?;
        let session = pool.CreateCaptureSession(&item)?;
        session.SetIsCursorCaptureEnabled(false)?;
        // Keep the Windows capture border enabled so capture is visible.
        let desc = D3D11_TEXTURE2D_DESC {
            Width: r.width,
            Height: r.height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..Default::default()
        };
        let mut staging = None;
        unsafe {
            device.CreateTexture2D(&desc, None, Some(&mut staging))?;
        }
        let staging =
            staging.ok_or_else(|| Error::Worker("D3D11 returned no staging texture".into()))?;
        session.StartCapture()?;
        Ok(Self {
            pool,
            session,
            context,
            staging,
            region: r.clone(),
            offset: ((r.x - m.region.x) as u32, (r.y - m.region.y) as u32),
            size: (size.Width, size.Height),
            ready,
            event,
            item,
            closed,
            closed_event,
            _device: device,
            _winrt_device: winrt,
        })
    }
    pub fn frame(&mut self) -> Result<Option<Frame>, Error> {
        if self.closed.load(Ordering::Acquire) {
            return Err(Error::Worker(
                "The captured monitor was disconnected or closed. Select a new region.".into(),
            ));
        }
        if !self.ready.swap(false, Ordering::AcqRel) {
            return Ok(None);
        }
        let frame = self.pool.TryGetNextFrame()?;
        let started = Instant::now();
        let size = frame.ContentSize()?;
        if (size.Width, size.Height) != self.size {
            return Err(Error::Region(
                "Display dimensions changed. Stop capture and reselect the region.".into(),
            ));
        }
        let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        let texture: ID3D11Texture2D = unsafe { access.GetInterface()? };
        let (x, y) = self.offset;
        let b = D3D11_BOX {
            left: x,
            top: y,
            front: 0,
            right: x + self.region.width,
            bottom: y + self.region.height,
            back: 1,
        };
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            self.context
                .CopySubresourceRegion(&self.staging, 0, 0, 0, 0, &texture, 0, Some(&b));
            self.context
                .Map(&self.staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
        }
        if mapped.pData.is_null() || (mapped.RowPitch as usize) < self.region.width as usize * 4 {
            unsafe {
                self.context.Unmap(&self.staging, 0);
            }
            return Err(Error::Worker(
                "D3D11 returned an invalid mapped surface".into(),
            ));
        }
        let width = self.region.width as usize;
        let height = self.region.height as usize;
        let mut rgba = vec![0; width * height * 4];
        // SAFETY: staging is mapped for read, rows are bounded by its dimensions
        // and RowPitch; Unmap follows immediately after the copy.
        for row in 0..height {
            let source = unsafe {
                std::slice::from_raw_parts(
                    (mapped.pData as *const u8).add(row * mapped.RowPitch as usize),
                    width * 4,
                )
            };
            let dest = &mut rgba[row * width * 4..(row + 1) * width * 4];
            for (s, d) in source
                .as_chunks::<4>()
                .0
                .iter()
                .zip(dest.as_chunks_mut::<4>().0.iter_mut())
            {
                d.copy_from_slice(&[s[2], s[1], s[0], 255]);
            }
        }
        unsafe {
            self.context.Unmap(&self.staging, 0);
        }
        frame.Close()?;
        Ok(Some(Frame {
            width: self.region.width,
            height: self.region.height,
            rgba,
            captured: Instant::now(),
            copy_ms: started.elapsed().as_secs_f32() * 1000.0,
        }))
    }
}
impl Drop for Backend {
    fn drop(&mut self) {
        let _ = self.pool.RemoveFrameArrived(self.event);
        let _ = self.item.RemoveClosed(self.closed_event);
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}
