extern crate bytes;

use bytes::{Buf, BytesMut};

fn main() {
    assert!(Vec::from(BytesMut::new()).is_empty());
    assert_eq!(Vec::from(BytesMut::from(&b"whole"[..])), b"whole");
    let mut advanced = BytesMut::from(&b"beforeafter"[..]);
    advanced.advance(6);
    assert_eq!(Vec::from(advanced), b"after");
    let mut shared = BytesMut::from(&b"firstsecond"[..]);
    let left = shared.split_to(5);
    assert_eq!(Vec::from(shared), b"second");
    assert_eq!(&left[..], b"first");
}
