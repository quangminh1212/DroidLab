//! Frame codec: round trips and the malformed inputs a hostile relay could send.

use droidlab_relay::{Frame, FrameError, MAX_PAYLOAD};

fn all() -> Vec<Frame> {
    vec![
        Frame::Open {
            stream: 1,
            port: 37123,
        },
        Frame::OpenOk { stream: 2 },
        Frame::OpenFail {
            stream: 3,
            reason: "refused".into(),
        },
        Frame::Data {
            stream: 4,
            data: vec![0, 1, 2, 255],
        },
        Frame::Close { stream: u32::MAX },
        Frame::Window {
            stream: 6,
            credit: 65536,
        },
    ]
}

#[test]
fn every_frame_round_trips() {
    for f in all() {
        assert_eq!(Frame::decode(&f.encode()).unwrap(), f);
    }
}

#[test]
fn wire_layout_is_pinned() {
    // Kotlin's codec test asserts these same bytes.
    assert_eq!(
        hex::encode(
            Frame::Open {
                stream: 1,
                port: 37123
            }
            .encode()
        ),
        "0100000001 9103".replace(' ', "")
    );
    assert_eq!(
        hex::encode(
            Frame::Data {
                stream: 4,
                data: vec![0, 1, 2, 255]
            }
            .encode()
        ),
        "04000000040001 02ff".replace(' ', "")
    );
    assert_eq!(
        hex::encode(
            Frame::Window {
                stream: 6,
                credit: 65536
            }
            .encode()
        ),
        "06000000060001 0000".replace(' ', "")
    );
    assert_eq!(
        hex::encode(Frame::Close { stream: 7 }.encode()),
        "0500000007"
    );
}

#[test]
fn malformed_input_is_an_error_not_a_panic() {
    assert_eq!(Frame::decode(&[]), Err(FrameError::Truncated));
    assert_eq!(Frame::decode(&[1, 0, 0]), Err(FrameError::Truncated));
    assert_eq!(
        Frame::decode(&[1, 0, 0, 0, 1, 9]),
        Err(FrameError::Truncated)
    ); // OPEN needs 2 bytes
    assert_eq!(
        Frame::decode(&[6, 0, 0, 0, 1, 0, 0]),
        Err(FrameError::Truncated)
    );
    assert_eq!(
        Frame::decode(&[99, 0, 0, 0, 1]),
        Err(FrameError::UnknownType(99))
    );
    let mut big = vec![4, 0, 0, 0, 1];
    big.extend(vec![0u8; MAX_PAYLOAD + 1]);
    assert_eq!(Frame::decode(&big), Err(FrameError::TooLarge));
}
