use smithplates_wire::{Record, decode, encode};

#[test]
fn required_zero_is_present() {
    assert!(decode(include_bytes!("../missing.bin")).is_err());
    let zero = decode(include_bytes!("../zero.bin")).unwrap();
    assert_eq!(zero.row_i_d, 0);
    assert_eq!(zero.delta, -128);
    for row_i_d in [0, i64::MIN, i64::MAX] {
        let value = Record { row_i_d, delta: 1 };
        assert_eq!(decode(&encode(&value).unwrap()).unwrap(), value);
    }
}
