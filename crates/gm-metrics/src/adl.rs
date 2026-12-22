//! Read-only PMLog metrics via the display driver's system ADL library.
use std::{
    ffi::{c_int, c_void},
    ptr::null_mut,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};

type Context = *mut c_void;
type Alloc = unsafe extern "system" fn(c_int) -> *mut c_void;
type Create = unsafe extern "C" fn(Alloc, c_int, *mut Context) -> c_int;
type Count = unsafe extern "C" fn(Context, *mut c_int) -> c_int;
type Query = unsafe extern "C" fn(Context, c_int, *mut PMLog) -> c_int;

#[repr(C)]
struct PMLog {
    size: c_int,
    // ADLPMLogDataOutput / ADLSingleSensorData { supported, value }.
    sensors: [[c_int; 2]; 256],
}

impl PMLog {
    fn read(&self) -> Option<(f32, f32)> {
        let [1, temp @ 1..=150] = self.sensors[8] else {
            return None;
        };
        let usage = match self.sensors[19] {
            [1, value @ 0..=100] => value,
            _ => 0,
        };
        Some((usage as f32, temp as f32))
    }
}

extern "C" {
    fn malloc(size: usize) -> *mut c_void;
}

unsafe extern "system" fn allocate(size: c_int) -> *mut c_void {
    if size <= 0 {
        return null_mut();
    }
    unsafe { malloc(size as usize) }
}

type Slot = Mutex<Option<(Instant, (f32, f32))>>;
pub(super) fn latest() -> Option<(f32, f32)> {
    static CACHE: OnceLock<Arc<Slot>> = OnceLock::new();
    let slot = CACHE.get_or_init(|| {
        let slot = Arc::new(Mutex::new(None));
        let writer = Arc::clone(&slot);
        let _ = std::thread::Builder::new()
            .name("display-metrics".into())
            .spawn(move || collect(&writer));
        slot
    });
    slot.lock()
        .ok()?
        .filter(|(at, _)| at.elapsed() < Duration::from_secs(5))
        .map(|(_, sample)| sample)
}

fn collect(slot: &Slot) -> Option<()> {
    // One process-lifetime context, owned solely by this thread. Resolve only
    // the published ADL2 functions from System32; never search the app folder.
    unsafe {
        let module = LoadLibraryExW(
            windows_sys::core::w!("atiadlxx.dll"),
            null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if module.is_null() {
            return None;
        }
        let create: Create = std::mem::transmute(GetProcAddress(
            module,
            c"ADL2_Main_Control_Create".as_ptr().cast(),
        )?);
        let count: Count = std::mem::transmute(GetProcAddress(
            module,
            c"ADL2_Adapter_NumberOfAdapters_Get".as_ptr().cast(),
        )?);
        let query: Query = std::mem::transmute(GetProcAddress(
            module,
            c"ADL2_New_QueryPMLogData_Get".as_ptr().cast(),
        )?);
        let mut ctx = null_mut();
        if create(allocate, 1, &mut ctx) != 0 || ctx.is_null() {
            return None;
        }
        loop {
            let mut n = 0;
            if count(ctx, &mut n) == 0 {
                for i in 0..n.min(64) {
                    let mut output = PMLog {
                        size: std::mem::size_of::<PMLog>() as i32,
                        sensors: [[0; 2]; 256],
                    };
                    if query(ctx, i, &mut output) == 0 {
                        if let Some(reading) = output.read() {
                            *slot.lock().ok()? = Some((Instant::now(), reading));
                            break;
                        }
                    }
                }
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires a supported display driver"]
    fn direct_gpu() {
        for _ in 0..25 {
            if let Some((usage, temp)) = latest() {
                println!("Direct GPU {temp} C, {usage}%");
                return;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        panic!("No direct GPU readings");
    }
}
