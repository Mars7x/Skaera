//! Without the `jpeg-xl` feature: a JPEG XL is known for what it is, and
//! says why it can't be shown.

use crate::{DecodeError, DecodeTarget, DecodedImage, ImageInfo};

fn left_out() -> DecodeError {
    DecodeError::Invalid("JPEG XL: this app was built without it".into())
}

pub(crate) fn probe(_: &[u8]) -> Result<ImageInfo, DecodeError> {
    Err(left_out())
}

pub(crate) fn decode(_: &[u8], _: DecodeTarget, _: bool) -> Result<DecodedImage, DecodeError> {
    Err(left_out())
}
