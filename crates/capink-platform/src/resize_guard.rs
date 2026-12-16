//! Guard for applying render-surface resize results to cached dimensions.

/// Applies a render-surface resize result to the cached `surface_dims`.
///
/// Advances `surface_dims` to `requested` only when the resize succeeded. On failure the
/// previous dimensions are retained so later resize events retry, and `on_failure`
/// receives `(requested, kept, error)` for logging.
pub(crate) fn apply_surface_resize<T, E>(
    surface_dims: &mut (u32, u32),
    requested: (u32, u32),
    result: Result<T, E>,
    on_failure: impl FnOnce((u32, u32), (u32, u32), &E),
) -> Result<T, E> {
    match result {
        Ok(value) => {
            *surface_dims = requested;
            Ok(value)
        }
        Err(err) => {
            on_failure(requested, *surface_dims, &err);
            Err(err)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::apply_surface_resize;

    #[test]
    fn resize_ok_advances_surface_dims() {
        let mut dims = (1920, 1080);
        let result =
            apply_surface_resize(&mut dims, (2560, 1440), Ok::<u32, &str>(7), |_, _, _| {
                panic!("failure callback must not run on success")
            });
        assert_eq!(result, Ok(7));
        assert_eq!(dims, (2560, 1440));
    }

    #[test]
    fn resize_err_keeps_previous_dims_and_reports_failure() {
        let mut dims = (1920, 1080);
        let mut failure = None;
        let result = apply_surface_resize(
            &mut dims,
            (2560, 1440),
            Err::<(), _>("D2DERR_RECREATE_TARGET"),
            |requested, kept, err| {
                failure = Some((requested, kept, *err));
            },
        );
        assert!(result.is_err());
        assert_eq!(dims, (1920, 1080));
        assert_eq!(
            failure,
            Some(((2560, 1440), (1920, 1080), "D2DERR_RECREATE_TARGET"))
        );
    }
}
