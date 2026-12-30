//! Typed codec for one unpacked Cap'n Proto message.

use capnp::{Error, Result, any_pointer, message, serialize};

pub mod wire_capnp {
    include!(concat!(env!("OUT_DIR"), "/wire_capnp.rs"));
}

mod model;
pub use model::*;

/// Maximum frame size including the segment table.
pub const MAX_MESSAGE_BYTES: usize = 8 * 1024 * 1024;

/// Allow one complete pointer validation pass and one pass to read the fields.
pub const MAX_TRAVERSAL_WORDS: usize = 2 * (MAX_MESSAGE_BYTES / 8);
pub const MAX_NESTING: i32 = 16;

fn check_size(bytes: usize) -> Result<()> {
    if bytes > MAX_MESSAGE_BYTES {
        return Err(Error::failed("message exceeds 8 MiB".into()));
    }
    Ok(())
}

fn serialize_message(message: &message::Builder<message::HeapAllocator>) -> Result<Vec<u8>> {
    check_size(serialize::compute_serialized_size_in_words(message) * 8)?;
    Ok(serialize::write_message_to_words(message))
}

fn parse_message(mut bytes: &[u8]) -> Result<message::Reader<serialize::BufferSegments<&[u8]>>> {
    check_size(bytes.len())?;
    let options = message::ReaderOptions {
        traversal_limit_in_words: Some(MAX_TRAVERSAL_WORDS),
        nesting_limit: MAX_NESTING,
    };
    let message = serialize::read_message_from_flat_slice(&mut bytes, options)?;
    if !bytes.is_empty() {
        return Err(Error::failed("trailing bytes after message".into()));
    }
    let root = message.get_root::<any_pointer::Reader<'_>>()?;
    if root.is_null() {
        return Err(Error::failed("missing root structure".into()));
    }
    // Follow even unknown pointers under the same reader limits.
    if root.target_size()?.cap_count != 0 {
        return Err(Error::failed("capabilities are unsupported".into()));
    }
    Ok(message)
}
