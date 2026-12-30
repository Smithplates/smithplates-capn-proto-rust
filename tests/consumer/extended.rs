use smithplates_wire::{decode, encode};

#[test]
fn accepts_older_messages_and_populates_new_fields() {
    let mut value = decode(include_bytes!("../old.bin")).unwrap();
    assert_eq!(value.title, "from Rust");
    assert_eq!(value.count, -13);
    assert_eq!(value.is_active, Some(true));
    assert_eq!(value.payload.as_deref(), Some(&b"bytes"[..]));
    assert_eq!(value.label, None);
    assert_eq!(value.revision, -9);
    assert_eq!(value.tiny, None);
    assert_eq!(value.small, None);
    assert_eq!(value.medium, None);
    assert_eq!(value.score, None);
    assert_eq!(value.weight, None);
    assert!(value.enabled);
    assert!(value.note.is_empty() && value.mask.is_empty());

    value.label = Some("added".into());
    value.revision = i64::MAX;
    value.tiny = Some(i8::MIN);
    value.small = Some(i16::MAX);
    value.medium = Some(i32::MIN);
    value.score = Some(1.25);
    value.weight = Some(-138.125);
    value.enabled = false;
    value.note = "東京".into();
    value.mask = vec![0, 2, 255];
    let frame = encode(&value).unwrap();
    assert_eq!(decode(&frame).unwrap(), value);
    std::fs::write("rust.bin", frame).unwrap();
}
