pub(crate) mod capture;
#[cfg(feature = "gui")]
pub(crate) use capture::monitor;
mod enumerate;
pub mod timing;

use crate::backend::{CaptureBackend, CaptureRequest, MidiSource};
use crate::{AppError, CaptureFile};

#[derive(Debug, Default, Clone, Copy)]
pub struct AlsaRawBackend;

impl CaptureBackend for AlsaRawBackend {
    fn enumerate(&self) -> Result<Vec<MidiSource>, AppError> {
        enumerate::rawmidi_sources()
    }

    fn record(&self, request: CaptureRequest) -> Result<CaptureFile, AppError> {
        capture::record(request)
    }
}

/// Normalises an ALSA error code.
///
/// The alsa crate stores either the negative function return value or its
/// positive errno magnitude depending on the internal helper used, so code
/// that compares against `libc` constants must use the absolute value.
fn alsa_errno(error: &alsa::Error) -> i32 {
    error.errno().abs()
}

pub(super) fn alsa_unavailable(error: alsa::Error) -> AppError {
    AppError::AlsaUnavailable {
        detail: error.to_string(),
    }
}

/// Maps errors from opening or configuring a device.
pub(super) fn map_open_error(error: &alsa::Error, device: &str) -> AppError {
    let detail = format!("cannot open {device}: {error}");
    match alsa_errno(error) {
        errno if errno == libc::EBUSY => AppError::AlsaBusy { detail },
        errno if errno == libc::EACCES || errno == libc::EPERM => {
            AppError::AlsaPermissionDenied { detail }
        }
        _ => AppError::AlsaUnavailable { detail },
    }
}

/// Maps errors while a capture is running; a vanished device is reported as
/// a disconnect rather than a generic failure.
pub(super) fn map_capture_error(error: &alsa::Error, device: &str) -> AppError {
    if alsa_errno(error) == libc::ENODEV {
        return AppError::AlsaDisconnected;
    }
    map_open_error(error, device)
}

#[cfg(test)]
mod tests {
    use super::{map_capture_error, map_open_error};

    fn alsa_error(func: &'static str, errno: libc::c_int) -> alsa::Error {
        alsa::Error::new(func, -errno)
    }

    #[test]
    fn busy_devices_report_a_busy_error() {
        let error = map_open_error(&alsa_error("snd_rawmidi_open", libc::EBUSY), "hw:1,0,0");
        assert!(matches!(error, crate::AppError::AlsaBusy { .. }));
        assert_eq!(error.exit_code(), 3);
    }

    #[test]
    fn permission_errors_are_distinct() {
        for errno in [libc::EACCES, libc::EPERM] {
            let error = map_open_error(&alsa_error("snd_rawmidi_open", errno), "hw:1,0,0");
            assert!(
                matches!(error, crate::AppError::AlsaPermissionDenied { .. }),
                "errno {errno} should map to permission denied"
            );
            assert_eq!(error.exit_code(), 4);
        }
    }

    #[test]
    fn missing_devices_are_unavailable() {
        let error = map_open_error(&alsa_error("snd_rawmidi_open", libc::ENOENT), "hw:9,9,9");
        assert!(matches!(error, crate::AppError::AlsaUnavailable { .. }));
    }

    #[test]
    fn vanished_devices_report_a_disconnect() {
        let error = map_capture_error(&alsa_error("snd_rawmidi_tread", libc::ENODEV), "hw:1,0,0");
        assert!(matches!(error, crate::AppError::AlsaDisconnected));
    }
}
