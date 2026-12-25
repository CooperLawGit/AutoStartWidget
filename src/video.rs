use super::*;
use windows::{
    core::{factory, Error, Interface, Result},
    Graphics::{
        Capture::*,
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
    },
    Win32::{
        Foundation::{E_FAIL, E_POINTER, HMODULE, HWND as Window},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::*,
            Dxgi::{Common::*, *},
        },
        System::WinRT::{Direct3D11::*, Graphics::Capture::IGraphicsCaptureItemInterop, *},
    },
};

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() }
    }
}

pub struct Video {
    session: GraphicsCaptureSession,
    pool: Direct3D11CaptureFramePool,
    chain: IDXGISwapChain,
    back: ID3D11Texture2D,
    context: ID3D11DeviceContext,
    crop: D3D11_BOX,
    _apartment: Apartment,
}
impl Video {
    pub unsafe fn start(source: HWND, dest: HWND, rect: RECT) -> Result<Self> {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        let apartment = Apartment;
        let item: GraphicsCaptureItem =
            factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?
                .CreateForWindow(Window(source))?;
        let size = item.Size()?;
        let mut bounds: RECT = zeroed();
        let mut crop = rect;
        // WGC generally excludes the invisible resize border included by GetWindowRect.
        use windows_sys::Win32::Graphics::Dwm::{
            DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS,
        };
        if DwmGetWindowAttribute(
            source,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&mut bounds as *mut RECT).cast(),
            size_of::<RECT>() as u32,
        ) >= 0
            && bounds.right - bounds.left == size.Width
            && bounds.bottom - bounds.top == size.Height
        {
            let Area(x, y, _, _) = ui::rect(source);
            OffsetRect(&mut crop, x - bounds.left, y - bounds.top);
        }
        if crop.left < 0 || crop.top < 0 || crop.right > size.Width || crop.bottom > size.Height {
            return Err(Error::from(E_FAIL));
        }
        let desc = DXGI_SWAP_CHAIN_DESC {
            BufferDesc: DXGI_MODE_DESC {
                Width: (crop.right - crop.left) as u32,
                Height: (crop.bottom - crop.top) as u32,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                ..Default::default()
            },
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 1,
            OutputWindow: Window(dest),
            Windowed: true.into(),
            SwapEffect: DXGI_SWAP_EFFECT_DISCARD,
            ..Default::default()
        };
        let (mut chain, mut device, mut context) = (None, None, None);
        D3D11CreateDeviceAndSwapChain(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&desc),
            Some(&mut chain),
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
        let device: IDXGIDevice = device.ok_or(E_FAIL)?.cast()?;
        let device: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&device)?.cast()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &device,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            size,
        )?;
        let session = pool.CreateCaptureSession(&item)?;
        let _ = session.SetIsCursorCaptureEnabled(false);
        let chain = chain.ok_or(E_FAIL)?;
        let back: ID3D11Texture2D = chain.GetBuffer(0)?;
        let video = Self {
            session,
            pool,
            chain,
            back,
            context: context.ok_or(E_FAIL)?,
            crop: D3D11_BOX {
                left: crop.left as u32,
                top: crop.top as u32,
                right: crop.right as u32,
                bottom: crop.bottom as u32,
                front: 0,
                back: 1,
            },
            _apartment: apartment,
        };
        video.session.StartCapture()?;
        Ok(video)
    }
    pub unsafe fn present(&self) -> Result<bool> {
        let frame = match self.pool.TryGetNextFrame() {
            Ok(f) => f,
            // A successful call with no frame returns a null WinRT object.
            Err(e) if e.code() == E_POINTER => return Ok(false),
            Err(e) => return Err(e),
        };
        let size = frame.ContentSize()?;
        if size.Width < self.crop.right as i32 || size.Height < self.crop.bottom as i32 {
            return Ok(false);
        }
        let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        let texture: ID3D11Texture2D = access.GetInterface()?;
        self.context
            .CopySubresourceRegion(&self.back, 0, 0, 0, 0, &texture, 0, Some(&self.crop));
        self.chain.Present(0, DXGI_PRESENT(0)).ok()?;
        Ok(true)
    }
}
impl Drop for Video {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}
