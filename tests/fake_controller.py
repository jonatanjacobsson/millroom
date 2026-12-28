"""A made-up MASSO controller on 127.0.0.1 that answers the few packets the program sends."""
import socket
import struct
import threading


def crc(body):
    """CRC-16/XMODEM over the bytes after the checksum, as the documented packets have it."""
    value = 0
    for byte in body:
        value ^= byte << 8
        for _ in range(8):
            value = (value << 1 ^ 0x1021 if value & 0x8000 else value << 1) & 0xFFFF
    return value


def packet_ok(data):
    return len(data) >= 5 and data[2:4] == b"\x03\x00" and struct.unpack("<H", data[:2])[0] == crc(data[2:])


def reply(kind, payload):
    body = bytes([0x03, 0x00, kind]) + payload
    return struct.pack("<H", crc(body)) + body


class FakeController(threading.Thread):
    def __init__(self, port):
        super().__init__(daemon=True)
        self.sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        self.sock.bind(("127.0.0.1", port))
        self.sock.settimeout(0.2)
        self.port = port
        self.stop = False
        self.uploads = []
        self.chunks = []
        self.usb = True
        self.active = 2  # running; 0 is idle

    def run(self):
        while not self.stop:
            try:
                data, addr = self.sock.recvfrom(4096)
            except socket.timeout:
                continue
            if not packet_ok(data):
                continue
            kind = data[4]
            if kind == 0x02:
                payload = bytes(7) + b"@5-Axis v5.09\x00" + bytes(20)
                self.sock.sendto(reply(0x02, payload[:41]), addr)
            elif kind == 0x03:
                self.sock.sendto(reply(0x03, struct.pack("<H", 12345) + b"\x00\x00\x00"), addr)
            elif kind == 0x01:
                status = bytearray(265)
                status[0] = 0
                status[1] = self.active
                status[2] = 0xFF
                status[3:7] = struct.pack("<I", 74)
                status[7] = 1
                status[8] = 0
                self.sock.sendto(reply(0x01, bytes(status)), addr)
            elif kind == 0x08:
                name = {1: b"Planfras", 2: b"3.5mm"}.get(data[5], b"")
                self.sock.sendto(reply(0x08, bytes([data[5]]) + name + b"\x00"), addr)
            elif kind == 0x0A:
                code = 0x00 if self.usb else 0xE9
                self.uploads.append(data)
                self.sock.sendto(reply(0x0A, bytes([code, 0, 0, 0, 0])), addr)
            elif kind == 0x0B:
                index = struct.unpack("<I", data[5:9])[0]
                length = struct.unpack("<I", data[9:13])[0]
                self.chunks.append(data[13 : 13 + length])
                self.sock.sendto(
                    reply(0x0B, bytes([0x00]) + struct.pack("<H", index + 1) + b"\x00\x00"),
                    addr,
                )

    def close(self):
        self.stop = True
        self.join(timeout=1)
        self.sock.close()
