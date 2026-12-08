import unittest

import satip_epg as s

SCAN = """[BBC One NI HD]
	SERVICE_ID = 6963
	VIDEO_PID = 5300
	AUDIO_PID = 5305 5301
	FREQUENCY = 10847000
	SYMBOL_RATE = 23000000
	INNER_FEC = 3/4
	MODULATION = PSK/8
	POLARIZATION = HORIZONTAL
	DELIVERY_SYSTEM = DVBS2

[BBC R Scot]
	SERVICE_ID = 6985
	AUDIO_PID = 6007
	FREQUENCY = 10847000
	SYMBOL_RATE = 23000000
	INNER_FEC = 3/4
	MODULATION = PSK/8
	POLARIZATION = HORIZONTAL
	DELIVERY_SYSTEM = DVBS2

[no pids]
	SERVICE_ID = 1
"""


def eit_section(service_id, mjd, start_bcd, duration_bcd, title, text=""):
    name = b"\x15" + title.encode()
    desc_text = b"\x15" + text.encode() if text else b""
    body = b"eng" + bytes([len(name)]) + name + bytes([len(desc_text)]) + desc_text
    descriptor = bytes([0x4D, len(body)]) + body
    event = (
        b"\x00\x01"
        + mjd.to_bytes(2, "big")
        + bytes(start_bcd)
        + bytes(duration_bcd)
        + bytes([0x80 | (len(descriptor) >> 8), len(descriptor) & 0xFF])
        + descriptor
    )
    payload = service_id.to_bytes(2, "big") + b"\xc1\x00\x00\x00\x01\x00\x01\x00\x00" + event
    length = len(payload) + 4
    header = bytes([0x4E, 0xF0 | (length >> 8), length & 0xFF])
    return header + payload + b"\x00\x00\x00\x00"


def ts_packets(section, pid=18):
    packets = []
    data = b"\x00" + section
    first = True
    while data:
        chunk, data = data[:184], data[184:]
        flag = 0x40 if first else 0x00
        header = bytes([0x47, flag | (pid >> 8), pid & 0xFF, 0x10])
        packets.append(header + chunk.ljust(184, b"\xff"))
        first = False
    return b"".join(packets)


class ChannelTests(unittest.TestCase):
    def test_scan_keeps_only_services_with_pids(self):
        names = [c["name"] for c in s.parse_channels(SCAN)]
        self.assertEqual(names, ["BBC One NI HD", "BBC R Scot"])

    def test_playlist_has_stable_ids_group_and_pids(self):
        text = s.m3u("http://box:8875", s.parse_channels(SCAN))
        self.assertIn('#EXTINF:-1 tvg-id="10847.6963" tvg-chno="1" group-title="tv",BBC One NI HD', text)
        self.assertIn('group-title="radio",BBC R Scot', text)
        self.assertIn("pids=0,17,18,5300,5305,5301", text)
        self.assertIn("freq=10847&pol=h", text)
        self.assertIn("msys=dvbs2&mtype=8psk", text)


class EitTests(unittest.TestCase):
    def test_pat_gives_the_pmt_pid_and_the_playlist_requests_it(self):
        entries = (6963).to_bytes(2, "big") + bytes([0xE0 | (263 >> 8), 263 & 0xFF])
        entries += (0).to_bytes(2, "big") + bytes([0xE0, 0x10])
        length = 5 + len(entries) + 4
        pat = bytes([0x00, 0xB0 | (length >> 8), length & 0xFF, 0, 1, 0xC1, 0, 0]) + entries + b"\0\0\0\0"
        pmts = s.pmt_pids_from_ts(ts_packets(pat, pid=0))
        self.assertEqual(pmts, {6963: 263})
        channel = s.parse_channels(SCAN)[0]
        channel["PMT_PID"] = str(pmts[6963])
        self.assertIn("pids=0,17,18,263,5300,5305,5301", s.stream_url("http://box:8875", channel))

    def test_a_section_becomes_a_programme_with_utc_times(self):
        section = eit_section(6963, 61032, (0x20, 0x30, 0x00), (0x00, 0x30, 0x00), "News", "Headlines")
        events = s.events_from_ts(ts_packets(section))
        self.assertEqual(len(events), 1)
        e = events[0]
        self.assertEqual(e["service_id"], 6963)
        self.assertEqual(e["title"], "News")
        self.assertEqual(e["desc"], "Headlines")
        self.assertEqual(e["stop"] - e["start"], 1800)
        self.assertEqual(e["start"], (61032 - 40587) * 86400 + 20 * 3600 + 30 * 60)

    def test_dvb_emphasis_and_line_break_codes_are_stripped_from_titles(self):
        section = eit_section(6963, 61032, (0x20, 0x30, 0x00), (0x00, 0x30, 0x00), "\u0086BBC News\u0087", "Top\u008a stories")
        events = s.events_from_ts(ts_packets(section))
        self.assertEqual(events[0]["title"], "BBC News")
        self.assertEqual(events[0]["desc"], "Top stories")

    def test_a_section_split_over_many_packets_is_reassembled(self):
        long_text = " ".join(["word"] * 48)
        section = eit_section(6963, 61032, (0x08, 0x00, 0x00), (0x01, 0x00, 0x00), "Film", long_text)
        events = s.events_from_ts(ts_packets(section))
        self.assertEqual(events[0]["desc"], long_text)
        self.assertEqual(events[0]["stop"] - events[0]["start"], 3600)

    def test_xmltv_maps_services_to_playlist_ids_and_escapes_text(self):
        channels = s.parse_channels(SCAN)
        section = eit_section(6963, 61032, (0x20, 0x30, 0x00), (0x00, 0x30, 0x00), "Q&A")
        xml = s.xmltv(channels, s.events_from_ts(ts_packets(section)))
        self.assertIn('<channel id="10847.6963">', xml)
        self.assertIn('channel="10847.6963"', xml)
        self.assertIn("<title>Q&amp;A</title>", xml)

    def test_events_for_unknown_services_are_dropped(self):
        channels = s.parse_channels(SCAN)
        section = eit_section(9999, 61032, (0x20, 0x30, 0x00), (0x00, 0x30, 0x00), "Other")
        xml = s.xmltv(channels, s.events_from_ts(ts_packets(section)))
        self.assertNotIn("Other", xml)


if __name__ == "__main__":
    unittest.main()
