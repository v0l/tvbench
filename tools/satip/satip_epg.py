import argparse
import datetime
import re
import sys
import urllib.request
from xml.sax.saxutils import escape

MJD_UNIX_EPOCH = 40587


def parse_channels(text):
    channels = []
    current = None
    for line in text.splitlines():
        line = line.strip()
        header = re.fullmatch(r"\[(.+)\]", line)
        if header:
            current = {"name": header.group(1)}
            channels.append(current)
        elif current is not None and "=" in line:
            key, value = (part.strip() for part in line.split("=", 1))
            current[key] = value
    return [c for c in channels if "SERVICE_ID" in c and ("VIDEO_PID" in c or "AUDIO_PID" in c)]


def channel_id(channel):
    return f"{int(channel['FREQUENCY']) // 1000}.{channel['SERVICE_ID']}"


def stream_url(base, channel):
    pids = ["0", "17", "18"]
    if "PMT_PID" in channel:
        pids.append(channel["PMT_PID"])
    for key in ("VIDEO_PID", "AUDIO_PID"):
        pids.extend(channel.get(key, "").split())
    pol = "h" if channel["POLARIZATION"].startswith("H") else "v"
    mtype = {"PSK/8": "8psk", "QPSK": "qpsk"}.get(channel["MODULATION"], "qpsk")
    msys = "dvbs2" if channel["DELIVERY_SYSTEM"] == "DVBS2" else "dvbs"
    fec = channel["INNER_FEC"].replace("/", "")
    return (
        f"{base}/?src=1&freq={int(channel['FREQUENCY']) // 1000}&pol={pol}&ro=0.35"
        f"&msys={msys}&mtype={mtype}&plts=on&sr={int(channel['SYMBOL_RATE']) // 1000}"
        f"&fec={fec}&pids={','.join(pids)}"
    )


def m3u(base, channels):
    lines = ["#EXTM3U"]
    for number, c in enumerate(channels, 1):
        kind = "radio" if "VIDEO_PID" not in c else "tv"
        lines.append(
            f'#EXTINF:-1 tvg-id="{channel_id(c)}" tvg-chno="{number}" group-title="{kind}",{c["name"]}'
        )
        lines.append(stream_url(base, c))
    return "\n".join(lines) + "\n"


def mjd_to_epoch(mjd, bcd):
    hours = (bcd[0] >> 4) * 10 + (bcd[0] & 15)
    minutes = (bcd[1] >> 4) * 10 + (bcd[1] & 15)
    seconds = (bcd[2] >> 4) * 10 + (bcd[2] & 15)
    return (mjd - MJD_UNIX_EPOCH) * 86400 + hours * 3600 + minutes * 60 + seconds


def bcd_seconds(bcd):
    return (
        ((bcd[0] >> 4) * 10 + (bcd[0] & 15)) * 3600
        + ((bcd[1] >> 4) * 10 + (bcd[1] & 15)) * 60
        + (bcd[2] >> 4) * 10
        + (bcd[2] & 15)
    )


def decode_text(raw):
    if not raw:
        return ""
    if raw[0] == 0x15:
        text = raw[1:].decode("utf-8", "replace")
    else:
        if raw[0] < 0x20:
            raw = raw[1:]
        text = raw.decode("latin-1", "replace")
    text = text.replace("\x8a", " ")
    text = "".join(c for c in text if not (0x80 <= ord(c) <= 0x9F or ord(c) < 0x20))
    return " ".join(text.split())


def short_event(descriptors):
    i = 0
    while i + 2 <= len(descriptors):
        tag, length = descriptors[i], descriptors[i + 1]
        body = descriptors[i + 2 : i + 2 + length]
        if tag == 0x4D and len(body) >= 5:
            name_len = body[3]
            name = decode_text(body[4 : 4 + name_len])
            text_len = body[4 + name_len] if len(body) > 4 + name_len else 0
            text = decode_text(body[5 + name_len : 5 + name_len + text_len])
            return name, text
        i += 2 + length
    return None


def parse_eit_section(section):
    table_id = section[0]
    if table_id != 0x4E and not 0x50 <= table_id <= 0x6F:
        return []
    service_id = (section[3] << 8) | section[4]
    end = 3 + (((section[1] & 0x0F) << 8) | section[2]) - 4
    i = 14
    events = []
    while i + 12 <= end:
        mjd = (section[i + 2] << 8) | section[i + 3]
        start = mjd_to_epoch(mjd, section[i + 4 : i + 7])
        duration = bcd_seconds(section[i + 7 : i + 10])
        loop = ((section[i + 10] & 0x0F) << 8) | section[i + 11]
        info = short_event(section[i + 12 : i + 12 + loop])
        if info and info[0]:
            events.append(
                {
                    "service_id": service_id,
                    "start": start,
                    "stop": start + duration,
                    "title": info[0],
                    "desc": info[1],
                }
            )
        i += 12 + loop
    return events


def sections_from_ts(data, pid=18):
    buffer = bytearray()
    for offset in range(0, len(data) - 187, 188):
        packet = data[offset : offset + 188]
        if packet[0] != 0x47 or (((packet[1] & 0x1F) << 8) | packet[2]) != pid:
            continue
        payload = 4 + (1 + packet[4] if packet[3] & 0x20 else 0)
        body = packet[payload:]
        if packet[1] & 0x40:
            pointer = body[0]
            buffer.extend(body[1 : 1 + pointer])
            yield from drain(buffer)
            buffer = bytearray(body[1 + pointer :])
        else:
            buffer.extend(body)
        yield from drain(buffer)


def pmt_pids_from_ts(data):
    pids = {}
    for section in sections_from_ts(data, pid=0):
        if section[0] != 0x00:
            continue
        end = 3 + (((section[1] & 0x0F) << 8) | section[2]) - 4
        for i in range(8, end, 4):
            program = (section[i] << 8) | section[i + 1]
            if program:
                pids[program] = ((section[i + 2] & 0x1F) << 8) | section[i + 3]
    return pids


def drain(buffer):
    while len(buffer) >= 3 and buffer[0] != 0xFF:
        length = 3 + (((buffer[1] & 0x0F) << 8) | buffer[2])
        if len(buffer) < length:
            return
        yield bytes(buffer[:length])
        del buffer[:length]


def events_from_ts(data):
    seen = {}
    for section in sections_from_ts(data):
        for event in parse_eit_section(section):
            seen[(event["service_id"], event["start"])] = event
    return sorted(seen.values(), key=lambda e: (e["service_id"], e["start"]))


def xmltime(epoch):
    return datetime.datetime.fromtimestamp(epoch, datetime.timezone.utc).strftime("%Y%m%d%H%M%S +0000")


def xmltv(channels, events):
    by_sid = {c["SERVICE_ID"]: c for c in channels}
    out = ['<?xml version="1.0" encoding="UTF-8"?>', '<tv generator-info-name="satip_epg">']
    for c in channels:
        out.append(
            f'<channel id="{channel_id(c)}"><display-name>{escape(c["name"])}</display-name></channel>'
        )
    for e in events:
        c = by_sid.get(str(e["service_id"]))
        if not c:
            continue
        out.append(
            f'<programme start="{xmltime(e["start"])}" stop="{xmltime(e["stop"])}" channel="{channel_id(c)}">'
            f'<title>{escape(e["title"])}</title>'
            + (f'<desc>{escape(e["desc"])}</desc>' if e["desc"] else "")
            + "</programme>"
        )
    out.append("</tv>")
    return "\n".join(out) + "\n"


def capture_eit(base, first_channel, seconds):
    url = stream_url(base, first_channel).split("&pids=")[0] + "&pids=0,18"
    chunks = []
    deadline = datetime.datetime.now() + datetime.timedelta(seconds=seconds)
    with urllib.request.urlopen(url, timeout=30) as response:
        while datetime.datetime.now() < deadline:
            chunk = response.read(188 * 64)
            if not chunk:
                break
            chunks.append(chunk)
    return b"".join(chunks)


def main(argv):
    parser = argparse.ArgumentParser()
    parser.add_argument("channels")
    parser.add_argument("--base", required=True)
    parser.add_argument("--seconds", type=int, default=90)
    parser.add_argument("--m3u", required=True)
    parser.add_argument("--xmltv", required=True)
    args = parser.parse_args(argv)
    channels = parse_channels(open(args.channels, encoding="utf-8").read())
    if not channels:
        print("no channels in scan file", file=sys.stderr)
        return 1
    data = capture_eit(args.base, channels[0], args.seconds)
    events = events_from_ts(data)
    pmts = pmt_pids_from_ts(data)
    for c in channels:
        pmt = pmts.get(int(c["SERVICE_ID"]))
        if pmt:
            c["PMT_PID"] = str(pmt)
    open(args.m3u, "w", encoding="utf-8").write(m3u(args.base, channels))
    open(args.xmltv, "w", encoding="utf-8").write(xmltv(channels, events))
    print(f"{len(channels)} channels, {len(events)} programmes")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
