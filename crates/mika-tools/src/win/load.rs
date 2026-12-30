//! Local PDH sample. Only numeric percentages leave the thread.
//! No command interpreter, external programs or privileged counters.
use crate::live_widgets::load::{gpu_busiest, Counters};
use std::mem::size_of;
use windows::core::{w, PCWSTR};
use windows::Win32::System::{
    Performance::*,
    SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
};

struct Query(PDH_HQUERY);
impl Drop for Query {
    fn drop(&mut self) {
        // SAFETY: the query was opened here and owns its counters.
        unsafe {
            let _ = PdhCloseQuery(self.0);
        }
    }
}
impl Query {
    fn new() -> Option<Self> {
        let mut h = PDH_HQUERY::default();
        // SAFETY: null source requests this machine's real-time counters.
        (unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut h) } == 0 && !h.is_invalid())
            .then(|| Self(h))
    }
    fn add(&self, path: PCWSTR) -> Option<PDH_HCOUNTER> {
        let mut h = PDH_HCOUNTER::default();
        // SAFETY: all paths are static NUL-terminated w! strings.
        (unsafe { PdhAddEnglishCounterW(self.0, path, 0, &mut h) } == 0 && !h.is_invalid())
            .then_some(h)
    }
    fn collect(&self) -> bool {
        // SAFETY: this handle is live and local to one worker.
        unsafe { PdhCollectQueryData(self.0) == 0 }
    }
}
fn double(v: PDH_FMT_COUNTERVALUE) -> Option<f64> {
    if v.CStatus > 1 {
        return None;
    }
    // SAFETY: only called after a successful PDH_FMT_DOUBLE collection.
    Some(unsafe { v.Anonymous.doubleValue }).filter(|x| x.is_finite())
}
fn value(counter: PDH_HCOUNTER) -> Option<f32> {
    let mut v = PDH_FMT_COUNTERVALUE::default();
    // SAFETY: collection precedes this call; the query still owns the counter.
    if unsafe { PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, None, &mut v) } != 0 {
        return None;
    }
    double(v).map(|x| x as f32)
}
fn gpu(counter: PDH_HCOUNTER) -> Option<f32> {
    let mut bytes = 0;
    let mut count = 0;
    // SAFETY: the first call obtains a byte count only. The second has an
    // aligned buffer bounded by that size; PDH stores the instance strings
    // there too. If the instance list grows we skip this measurement.
    unsafe {
        if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, None)
            != PDH_MORE_DATA
            || bytes == 0
            || bytes > 4 * 1024 * 1024
        {
            return None;
        }
        let capacity = (bytes as usize).div_ceil(size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>());
        let mut data = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); capacity];
        if PdhGetFormattedCounterArrayW(
            counter,
            PDH_FMT_DOUBLE,
            &mut bytes,
            &mut count,
            Some(data.as_mut_ptr()),
        ) != 0
        {
            return None;
        }
        let rows = data
            .get(..count as usize)?
            .iter()
            .filter_map(|item| {
                if item.szName.is_null() {
                    return None;
                }
                Some((item.szName.to_string().ok()?, double(item.FmtValue)?))
            })
            .collect::<Vec<_>>();
        gpu_busiest(rows.iter().map(|(name, v)| (name.as_str(), *v)))
    }
}
fn ram() -> Option<f32> {
    let mut data = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: the structure size matches the writable output buffer.
    unsafe {
        GlobalMemoryStatusEx(&mut data).ok()?;
    }
    let used = data.ullTotalPhys.checked_sub(data.ullAvailPhys)?;
    if data.ullTotalPhys == 0 {
        return None;
    }
    Some((100.0 * used as f64 / data.ullTotalPhys as f64) as f32)
}
pub fn sample() -> Counters {
    let mut answer = Counters {
        memory: ram(),
        ..Default::default()
    };
    let Some(query) = Query::new() else {
        return answer;
    };
    let cpu = query.add(w!(r"\Processor(_Total)\% Processor Time"));
    let disks = query.add(w!(r"\PhysicalDisk(_Total)\% Idle Time"));
    let engines = query.add(w!(r"\GPU Engine(*)\Utilization Percentage"));
    if !query.collect() {
        return answer;
    }
    std::thread::sleep(std::time::Duration::from_millis(500));
    if query.collect() {
        answer.cpu = cpu.and_then(value);
        answer.disk = disks.and_then(value).map(|idle| 100.0 - idle);
        answer.gpu = engines.and_then(gpu);
    }
    answer
}
