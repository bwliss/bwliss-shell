// SPDX-License-Identifier: LicenseRef-Unknown
//! Shared effect-geometry ABI loaded from `libglint.so`.

pub use glint::effects::{EffectsError, EffectsGeometry, DEFAULT_LIBRARY, LIBRARY_ENV};

#[cfg(test)]
mod tests {
    use super::*;
    use glint::CornerRadius;
    use std::path::Path;

    #[test]
    fn default_installed_path_is_absolute() {
        assert!(Path::new(DEFAULT_LIBRARY).is_absolute());
    }

    #[test]
    fn explicit_relative_path_is_rejected_with_path_context() {
        let error = EffectsGeometry::load(Path::new("libglint.so"))
            .err()
            .unwrap();
        assert!(matches!(error, EffectsError::Load { .. }));
        let message = error.to_string();
        assert!(message.contains("libglint.so"), "{message}");
        assert!(message.contains(LIBRARY_ENV), "{message}");
    }

    #[test]
    fn configured_shared_library_matches_glint_fit() {
        let Some(path) = std::env::var_os(LIBRARY_ENV) else {
            return;
        };
        let effects = EffectsGeometry::load(Path::new(&path)).expect("explicit libglint");
        assert_eq!(effects.abi_version(), Some(glint::ffi::ABI_VERSION));
        let input = [30.0, 10.0, 45.0, 2.0];
        let (width, height) = (80.0, 50.0);
        let fitted = effects.fit_radii(input, width, height).unwrap();
        let expected = CornerRadius {
            top_left: input[0],
            top_right: input[1],
            bottom_right: input[2],
            bottom_left: input[3],
        }
        .fitted(width, height);
        assert_eq!(
            fitted,
            [
                expected.top_left,
                expected.top_right,
                expected.bottom_right,
                expected.bottom_left
            ]
        );
        assert!(effects.fit_radii(input, 0.0, height).is_err());
    }
}
