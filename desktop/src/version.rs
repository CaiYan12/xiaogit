//! Version formatting shared by `build.rs` (Windows version resource) and the binary.
//!
//! `desktop/version.json` is the single source of truth: `upstream` is the
//! three-part version mirrored from the upstream `package.json`, `revision` is
//! the desktop-only revision (0 until a desktop-only release).

/// Version shown to users and in release asset names: `1.1.2` when revision is
/// 0, otherwise `1.1.2.<revision>`. Used by the binary (and covered by tests).
#[allow(dead_code)]
pub fn display_version(upstream: &str, revision: u32) -> String {
    if revision == 0 {
        upstream.to_string()
    } else {
        format!("{upstream}.{revision}")
    }
}

/// Four-part Windows file version: `1.1.2.0` when revision is 0, otherwise the
/// revision fills the fourth part. Used by `build.rs` (and covered by tests).
#[allow(dead_code)]
pub fn file_version(upstream: &str, revision: u32) -> [u16; 4] {
    let parts: Vec<&str> = upstream.split('.').collect();
    assert!(
        parts.len() == 3,
        "upstream version must have exactly three numeric parts, got {upstream:?}"
    );
    let parse = |part: &str| {
        part.parse::<u16>()
            .unwrap_or_else(|_| panic!("upstream version part must be a number, got {part:?}"))
    };
    [
        parse(parts[0]),
        parse(parts[1]),
        parse(parts[2]),
        u16::try_from(revision).expect("desktop revision must fit in 16 bits"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revision_zero_shows_three_parts() {
        assert_eq!(display_version("1.1.2", 0), "1.1.2");
    }

    #[test]
    fn positive_revision_shows_four_parts() {
        assert_eq!(display_version("1.1.2", 3), "1.1.2.3");
    }

    #[test]
    fn file_version_pads_revision_zero() {
        assert_eq!(file_version("1.1.2", 0), [1, 1, 2, 0]);
    }

    #[test]
    fn file_version_uses_revision_as_fourth_part() {
        assert_eq!(file_version("1.1.2", 3), [1, 1, 2, 3]);
    }

    #[test]
    #[should_panic]
    fn file_version_rejects_extra_parts() {
        file_version("1.1.2.3", 0);
    }
}
