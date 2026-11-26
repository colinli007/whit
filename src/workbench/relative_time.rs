//! "3 分钟前": how long ago a commit was, in the words and thresholds of the
//! git extension's `fromNow`,
//! and the date itself as VS Code writes it in Chinese.

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
const WEEK: i64 = 7 * DAY;
const MONTH: i64 = 30 * DAY;
const YEAR: i64 = 365 * DAY;

/// Describes `then` relative to `now`, both in seconds since the epoch, as
/// the git extension's `fromNow(date, true, true)` does for blame: within 30
/// seconds either way is 现在; further in the future, how long until then.
pub fn relative_time(then: i64, now: i64) -> String {
    let seconds = now - then;
    if seconds < -30 {
        return format!("{} 后", duration(-seconds));
    }
    if seconds < 30 {
        return "现在".to_owned();
    }
    if seconds < MINUTE {
        format!("{seconds} 秒前")
    } else if seconds < HOUR {
        format!("{} 分钟前", seconds / MINUTE)
    } else if seconds < DAY {
        format!("{} 小时前", seconds / HOUR)
    } else if seconds < WEEK {
        format!("{} 天前", seconds / DAY)
    } else if seconds < MONTH {
        format!("{} 周前", seconds / WEEK)
    } else if seconds < YEAR {
        format!("{} 个月前", seconds / MONTH)
    } else {
        format!("{} 年前", seconds / YEAR)
    }
}

/// `fromNow` without the 「前」, for a time to come.
fn duration(seconds: i64) -> String {
    if seconds < MINUTE {
        format!("{seconds} 秒")
    } else if seconds < HOUR {
        format!("{} 分钟", seconds / MINUTE)
    } else if seconds < DAY {
        format!("{} 小时", seconds / HOUR)
    } else if seconds < WEEK {
        format!("{} 天", seconds / DAY)
    } else if seconds < MONTH {
        format!("{} 周", seconds / WEEK)
    } else if seconds < YEAR {
        format!("{} 个月", seconds / MONTH)
    } else {
        format!("{} 年", seconds / YEAR)
    }
}

/// Seconds since the epoch.
pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}

/// A moment as the local clock shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

/// `seconds` since the epoch in the local time zone.
pub fn local_time(seconds: i64) -> LocalTime {
    let time = seconds as libc::time_t;
    // SAFETY: `localtime_r` writes only into `tm`, which outlives the call.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&time, &mut tm);
        tm
    };
    LocalTime {
        year: tm.tm_year + 1900,
        month: tm.tm_mon as u32 + 1,
        day: tm.tm_mday as u32,
        hour: tm.tm_hour as u32,
        minute: tm.tm_min as u32,
        second: tm.tm_sec as u32,
    }
}

impl LocalTime {
    /// `2026/11/20 19:06:58`: JavaScript's `toLocaleString()` in `zh-CN`,
    /// which VS Code's blame uses for `${authorDate}`.
    pub fn short(self) -> String {
        format!(
            "{}/{}/{} {:02}:{:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }

    /// `2026年11月20日 19:06`: the long date VS Code's blame hover shows.
    pub fn long(self) -> String {
        format!(
            "{}年{}月{}日 {:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thresholds_match_vs_code() {
        let now = 1_700_000_000;
        let ago = |seconds| relative_time(now - seconds, now);
        assert_eq!(ago(-10), "现在");
        assert_eq!(ago(-30), "现在");
        assert_eq!(ago(-31), "31 秒 后");
        assert_eq!(ago(-2 * HOUR), "2 小时 后");
        assert_eq!(ago(29), "现在");
        assert_eq!(ago(30), "30 秒前");
        assert_eq!(ago(59), "59 秒前");
        assert_eq!(ago(MINUTE), "1 分钟前");
        assert_eq!(ago(59 * MINUTE + 59), "59 分钟前");
        assert_eq!(ago(HOUR), "1 小时前");
        assert_eq!(ago(14 * HOUR), "14 小时前");
        assert_eq!(ago(6 * DAY), "6 天前");
        assert_eq!(ago(WEEK), "1 周前");
        assert_eq!(ago(29 * DAY), "4 周前");
        assert_eq!(ago(30 * DAY), "1 个月前");
        assert_eq!(ago(364 * DAY), "12 个月前");
        assert_eq!(ago(YEAR), "1 年前");
    }

    #[test]
    fn dates_as_vs_code_writes_them_in_chinese() {
        let time = LocalTime {
            year: 2026,
            month: 1,
            day: 5,
            hour: 9,
            minute: 3,
            second: 7,
        };
        assert_eq!(time.short(), "2026/1/5 09:03:07");
        assert_eq!(time.long(), "2026年1月5日 09:03");
        // The local clock agrees with itself a day later.
        let a = local_time(1_700_000_000);
        let b = local_time(1_700_000_000 + DAY);
        assert_eq!((a.hour, a.minute, a.second), (b.hour, b.minute, b.second));
    }
}
