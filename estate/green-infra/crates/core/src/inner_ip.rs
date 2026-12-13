use boundary::{EcnCodepoint, INNER_IP_UDP_LEN, INNER_IPV6_LEN, PAYLOAD_OFFSET, WG_HEADER_LEN};

const IPV6_NEXT_HEADER_UDP: u8 = 17;

/// Inner IPv6 + UDP 4-tuple carried inside `[16..64]` of a WireGuard tunnel packet.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct InnerTuple {
    pub src_ip: [u8; 16],
    pub dst_ip: [u8; 16],
    pub src_port: u16,
    pub dst_port: u16,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct ParsedInnerPacket {
    pub tuple: InnerTuple,
    pub ecn: EcnCodepoint,
    pub quic_payload_len: usize,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum InnerIpError {
    BufferTooSmall,
    InvalidVersion,
    UnsupportedNextHeader,
    LengthMismatch,
    BadUdpChecksum,
}

/// Stamps the 48B IPv6 (40B) + UDP (8B) inner header onto `buf[16..64]`
/// using payload already staged in `buf[64..64 + quic_payload_len]`.
pub fn stamp_ipv6_udp(
    buf: &mut [u8],
    tuple: &InnerTuple,
    quic_payload_len: usize,
    ecn: EcnCodepoint,
) -> Result<(), InnerIpError> {
    let total_inner = INNER_IP_UDP_LEN.saturating_add(quic_payload_len);
    if buf.len() < WG_HEADER_LEN + total_inner {
        return Err(InnerIpError::BufferTooSmall);
    }

    let udp_len = (8 + quic_payload_len) as u16;
    let flow = (6u32 << 28) | ((ecn.to_bits() as u32) << 20);

    // 40B IPv6 header at [16..56]
    buf[16..20].copy_from_slice(&flow.to_be_bytes());
    buf[20..22].copy_from_slice(&udp_len.to_be_bytes());
    buf[22] = IPV6_NEXT_HEADER_UDP;
    buf[23] = 64;
    buf[24..40].copy_from_slice(&tuple.src_ip);
    buf[40..56].copy_from_slice(&tuple.dst_ip);

    // 8B UDP header at [56..64]
    buf[56..58].copy_from_slice(&tuple.src_port.to_be_bytes());
    buf[58..60].copy_from_slice(&tuple.dst_port.to_be_bytes());
    buf[60..62].copy_from_slice(&udp_len.to_be_bytes());
    buf[62..64].copy_from_slice(&[0, 0]);

    let csum = compute_ipv6_udp_checksum(
        &tuple.src_ip,
        &tuple.dst_ip,
        &buf[56..PAYLOAD_OFFSET + quic_payload_len],
    );
    let wire_csum = if csum == 0 { 0xFFFF } else { csum };
    buf[62..64].copy_from_slice(&wire_csum.to_be_bytes());
    Ok(())
}

/// Validates and strips the 48B IPv6/UDP header at `buf[16..64]`.
pub fn strip_ipv6_udp(buf: &[u8], payload_len: usize) -> Result<ParsedInnerPacket, InnerIpError> {
    if payload_len < INNER_IP_UDP_LEN || buf.len() < WG_HEADER_LEN + payload_len {
        return Err(InnerIpError::BufferTooSmall);
    }
    let ip = &buf[WG_HEADER_LEN..WG_HEADER_LEN + payload_len];
    if (ip[0] >> 4) != 6 {
        return Err(InnerIpError::InvalidVersion);
    }
    if ip[6] != IPV6_NEXT_HEADER_UDP {
        return Err(InnerIpError::UnsupportedNextHeader);
    }

    let traffic_class = ((ip[0] & 0x0F) << 4) | (ip[1] >> 4);
    let ecn = EcnCodepoint::from_bits(traffic_class);
    let ipv6_payload_len = u16::from_be_bytes([ip[4], ip[5]]) as usize;
    if ipv6_payload_len + INNER_IPV6_LEN != payload_len {
        return Err(InnerIpError::LengthMismatch);
    }

    let udp = &ip[INNER_IPV6_LEN..];
    let udp_len = u16::from_be_bytes([udp[4], udp[5]]) as usize;
    if udp_len != ipv6_payload_len || udp_len < 8 {
        return Err(InnerIpError::LengthMismatch);
    }

    let mut src_ip = [0u8; 16];
    let mut dst_ip = [0u8; 16];
    src_ip.copy_from_slice(&ip[8..24]);
    dst_ip.copy_from_slice(&ip[24..40]);

    if u16::from_be_bytes([udp[6], udp[7]]) == 0 {
        return Err(InnerIpError::BadUdpChecksum);
    }
    if compute_ipv6_udp_checksum(&src_ip, &dst_ip, udp) != 0 {
        return Err(InnerIpError::BadUdpChecksum);
    }

    Ok(ParsedInnerPacket {
        tuple: InnerTuple {
            src_ip,
            dst_ip,
            src_port: u16::from_be_bytes([udp[0], udp[1]]),
            dst_port: u16::from_be_bytes([udp[2], udp[3]]),
        },
        ecn,
        quic_payload_len: udp_len - 8,
    })
}

fn compute_ipv6_udp_checksum(src_ip: &[u8; 16], dst_ip: &[u8; 16], udp_packet: &[u8]) -> u16 {
    let mut sum = 0u32;
    sum = add_bytes(sum, src_ip);
    sum = add_bytes(sum, dst_ip);
    let upper_len = (udp_packet.len() as u32).to_be_bytes();
    sum = add_bytes(sum, &upper_len);
    sum = add_bytes(sum, &[0, 0, 0, IPV6_NEXT_HEADER_UDP]);
    sum = add_bytes(sum, udp_packet);

    while (sum >> 16) != 0 {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    !(sum as u16)
}

fn add_bytes(mut sum: u32, bytes: &[u8]) -> u32 {
    let mut i = 0;
    while i + 1 < bytes.len() {
        sum += u16::from_be_bytes([bytes[i], bytes[i + 1]]) as u32;
        i += 2;
    }
    if i < bytes.len() {
        sum += ((bytes[i] as u16) << 8) as u32;
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamp_and_strip_ipv6_udp_round_trip() {
        let mut buf = [0u8; 256];
        let payload = b"hello quinn payload";
        buf[64..64 + payload.len()].copy_from_slice(payload);

        let tuple = InnerTuple {
            src_ip: [0xfd, 0x10, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1],
            dst_ip: [0xfd, 0x10, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2],
            src_port: 51820,
            dst_port: 4433,
        };

        stamp_ipv6_udp(&mut buf, &tuple, payload.len(), EcnCodepoint::Ect0).unwrap();
        let parsed = strip_ipv6_udp(&buf, INNER_IP_UDP_LEN + payload.len()).unwrap();
        assert_eq!(parsed.tuple, tuple);
        assert_eq!(parsed.ecn, EcnCodepoint::Ect0);
        assert_eq!(parsed.quic_payload_len, payload.len());
    }
}
