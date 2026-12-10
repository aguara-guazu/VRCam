//! Local time with its difference from UTC.

use crate::dng::Timestamp;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};

pub fn now() -> Timestamp {
    unsafe {
        let st = GetLocalTime();
        let mut tz = TIME_ZONE_INFORMATION::default();
        // 1 = standard time, 2 = daylight saving time; any other value leaves
        // only the base difference.
        let bias = match GetTimeZoneInformation(&mut tz) {
            1 => tz.Bias + tz.StandardBias,
            2 => tz.Bias + tz.DaylightBias,
            _ => tz.Bias,
        };
        Timestamp {
            year: st.wYear,
            month: st.wMonth as u8,
            day: st.wDay as u8,
            hour: st.wHour as u8,
            minute: st.wMinute as u8,
            second: st.wSecond as u8,
            millis: st.wMilliseconds,
            utc_offset_min: (-bias) as i16,
        }
    }
}

/// `18:20:11.123`, for the console log.
pub fn clock() -> String {
    let t = now();
    format!("{:02}:{:02}:{:02}.{:03}", t.hour, t.minute, t.second, t.millis)
}
