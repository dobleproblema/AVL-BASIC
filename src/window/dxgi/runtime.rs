//! Only graphics windows load Direct3D and Direct2D. Keep both system DLLs
//! alive until the presenter has released every COM object they implement.
use std::ptr::{null, null_mut};
use windows::core::{s, w, Error, OutRef, Ref, Result, HRESULT, PCWSTR};
use windows::Win32::Foundation::{FreeLibrary, E_FAIL, HMODULE};
use windows::Win32::Graphics::Direct2D::{ID2D1Device, D2D1_CREATION_PROPERTIES};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};

struct Module(HMODULE);

impl Module {
    fn open(name: PCWSTR) -> Result<Self> {
        unsafe { LoadLibraryExW(name, None, LOAD_LIBRARY_SEARCH_SYSTEM32).map(Self) }
    }
}

impl Drop for Module {
    fn drop(&mut self) {
        unsafe {
            let _ = FreeLibrary(self.0);
        }
    }
}

pub(super) struct Runtime {
    d3d: Module,
    d2d: Module,
}

impl Runtime {
    pub(super) fn load() -> Result<Self> {
        Ok(Self {
            d3d: Module::open(w!("d3d11.dll"))?,
            d2d: Module::open(w!("d2d1.dll"))?,
        })
    }

    pub(super) fn device(&self) -> Result<(ID3D11Device, ID3D11DeviceContext)> {
        let mut device = None;
        let mut context = None;
        unsafe {
            let create: PFN_D3D11_CREATE_DEVICE =
                std::mem::transmute(GetProcAddress(self.d3d.0, s!("D3D11CreateDevice")));
            create.ok_or_else(Error::from_thread)?(
                Ref::default(),
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT.0,
                null(),
                0,
                D3D11_SDK_VERSION,
                (&mut device).into(),
                null_mut(),
                (&mut context).into(),
            )
            .ok()?;
        }
        device.zip(context).ok_or_else(|| Error::from(E_FAIL))
    }

    pub(super) fn drawing_device(&self, dxgi: &IDXGIDevice) -> Result<ID2D1Device> {
        type CreateDevice = unsafe extern "system" fn(
            Ref<IDXGIDevice>,
            *const D2D1_CREATION_PROPERTIES,
            OutRef<ID2D1Device>,
        ) -> HRESULT;
        let mut device = None;
        unsafe {
            let create: Option<CreateDevice> =
                std::mem::transmute(GetProcAddress(self.d2d.0, s!("D2D1CreateDevice")));
            create.ok_or_else(Error::from_thread)?(dxgi.into(), null(), (&mut device).into())
                .ok()?;
        }
        device.ok_or_else(|| Error::from(E_FAIL))
    }
}
