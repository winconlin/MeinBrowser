use super::*;

#[test]
#[should_panic(expected = "länger als 2^128 - 1 Bit")]
fn message_length_is_limited() {
    let mut context = Sha512::new_512();
    context.length = MAX_BYTES - 1;
    context.update(b"a");
    assert_eq!(context.length, MAX_BYTES);
    context.update(b"a");
}

#[test]
fn length_field_keeps_all_128_bits() {
    // Beim letzten Block einer Nachricht dieser Länge bleiben 127 Bytes
    // belegt. Das Längenfeld muss vollständig in den zweiten Block.
    let mut context = Sha512::new_512();
    context.length = MAX_BYTES;
    context.filled = BLOCK - 1;
    let mut expected = H512;
    let mut block = [0; BLOCK];
    block[BLOCK - 1] = 0x80;
    compress(&mut expected, &block);
    block.fill(0);
    block[BLOCK - LENGTH_BYTES..].copy_from_slice(&(u128::MAX - 7).to_be_bytes());
    compress(&mut expected, &block);
    let bytes: Vec<u8> = expected.into_iter().flat_map(u64::to_be_bytes).collect();
    assert_eq!(context.finalize().as_bytes(), bytes);
}
