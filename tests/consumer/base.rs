use smithplates_wire::{MAX_MESSAGE_BYTES, MAX_NESTING, Record, decode, encode};

fn record() -> Record {
    Record {
        title: "from Rust".into(),
        count: -13,
        is_active: Some(true),
        payload: Some(b"bytes".to_vec()),
    }
}

#[test]
fn independent_messages_and_reverse_exchange() {
    assert_eq!(
        decode(include_bytes!("../cpp.bin")).unwrap(),
        Record {
            title: "from C++".into(),
            count: 42,
            is_active: Some(false),
            payload: Some(vec![0, 255, 66]),
        }
    );
    assert_eq!(
        decode(include_bytes!("../newer.bin")).unwrap(),
        Record {
            title: "newer".into(),
            count: 7,
            is_active: None,
            payload: None,
        }
    );
    assert!(decode(include_bytes!("../missing.bin")).is_err());
    let bytes = encode(&record()).unwrap();
    assert_eq!(bytes, encode(&record()).unwrap());
    std::fs::write("rust.bin", bytes).unwrap();
}

#[test]
fn distinguishes_absent_empty_false_and_zero() {
    for is_active in [Some(false), Some(true), None] {
        for payload in [None, Some(Vec::new()), Some(vec![9; 64 * 1024])] {
            let value = Record {
                title: String::new(),
                count: 0,
                is_active,
                payload,
            };
            let mut unaligned = vec![0];
            unaligned.extend(encode(&value).unwrap());
            assert_eq!(value, decode(&unaligned[1..]).unwrap());
        }
    }
}

#[test]
fn rejects_malformed_frames_and_text() {
    let mut frame = encode(&record()).unwrap();
    for len in 0..frame.len() {
        assert!(decode(&frame[..len]).is_err(), "accepted {len} bytes");
    }
    let doubled = frame.repeat(2);
    assert!(decode(&doubled).is_err());
    frame.push(0);
    assert!(decode(&frame).is_err());
    frame.pop();
    let pos = frame.windows(9).position(|s| s == b"from Rust").unwrap();
    frame[pos] = 0xff;
    assert!(decode(&frame).is_err());
    frame[pos] = b'f';
    frame[pos + 9] = 1; // missing text terminator
    assert!(decode(&frame).is_err());
    assert!(decode(&[0xff; 16]).is_err());
    assert!(decode(&segment(&[0])).is_err()); // null root
    assert!(decode(&segment(&[1 << 48])).is_err()); // missing pointer word
    assert!(decode(&segment(&[3])).is_err()); // capability
}

fn segment(words: &[u64]) -> Vec<u8> {
    let header = (words.len() as u64) << 32;
    std::iter::once(header)
        .chain(words.iter().copied())
        .flat_map(u64::to_le_bytes)
        .collect()
}

#[test]
fn bounds_input_output_and_pointer_traversal() {
    let mut value = record();
    value.payload = Some(vec![1; MAX_MESSAGE_BYTES]);
    assert!(encode(&value).is_err());
    value.title.clear();
    assert!(encode(&value).is_err()); // segment table and object overhead
    assert!(decode(&vec![0; MAX_MESSAGE_BYTES + 1]).is_err());

    // One pointer per struct, each pointing at the next word.
    let mut chain = vec![1 << 48; MAX_NESTING as usize + 1];
    chain.push(0);
    assert_eq!(
        decode(&segment(&chain)).unwrap_err().kind,
        capnp::ErrorKind::MessageIsTooDeeplyNested
    );

    // Seventeen byte-list pointers share a 1 MiB allocation.
    let length = 1_u64 << 20;
    let mut words = vec![17 << 48];
    for offset in (0..17).rev() {
        words.push((length << 35) | (2 << 32) | (offset << 2) | 1);
    }
    words.resize(words.len() + length as usize / 8, 0);
    assert_eq!(
        decode(&segment(&words)).unwrap_err().kind,
        capnp::ErrorKind::ReadLimitExceeded
    );
}
