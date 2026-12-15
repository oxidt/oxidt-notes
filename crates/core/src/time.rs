use std::fmt;

use jiff::Timestamp;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A UTC timestamp with millisecond precision. Written as RFC 3339 (`2026-01-31T09:00:00.000Z`).
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct TimestampMillis(i64);

impl TimestampMillis {
    #[must_use]
    pub const fn from_millis(milliseconds: i64) -> Self {
        Self(milliseconds)
    }

    #[must_use]
    pub const fn as_millis(self) -> i64 {
        self.0
    }

    #[must_use]
    pub fn now() -> Self {
        Self(Timestamp::now().as_millisecond())
    }
}

impl fmt::Display for TimestampMillis {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match Timestamp::from_millisecond(self.0) {
            Ok(value) => write!(formatter, "{value:.3}"),
            Err(_) => write!(formatter, "{}ms since Unix epoch", self.0),
        }
    }
}

impl Serialize for TimestampMillis {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let value = Timestamp::from_millisecond(self.0)
            .map_err(|_| serde::ser::Error::custom("timestamp is outside the RFC 3339 range"))?;
        serializer.collect_str(&format_args!("{value:.3}"))
    }
}

impl<'de> Deserialize<'de> for TimestampMillis {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        let parsed: Timestamp = value.parse().map_err(serde::de::Error::custom)?;
        if parsed.subsec_nanosecond() % 1_000_000 != 0 {
            return Err(serde::de::Error::custom(
                "timestamp has precision finer than milliseconds",
            ));
        }
        Ok(Self(parsed.as_millisecond()))
    }
}

#[cfg(test)]
mod tests {
    use super::TimestampMillis;

    #[test]
    fn writes_and_reads_rfc_3339_with_milliseconds() {
        let time = TimestampMillis::from_millis(1_769_850_000_123);
        assert_eq!(time.to_string(), "2026-01-31T09:00:00.123Z");
        let json = serde_json::to_string(&time).unwrap();
        assert_eq!(json, "\"2026-01-31T09:00:00.123Z\"");
        assert_eq!(
            serde_json::from_str::<TimestampMillis>(&json).unwrap(),
            time
        );
        assert!(serde_json::from_str::<TimestampMillis>("\"2026-01-31T09:00:00.1234Z\"").is_err());
    }
}
