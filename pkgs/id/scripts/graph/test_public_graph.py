"""Offline oracles for Launchpad reads. No test contacts a live graph."""
from contextlib import closing, redirect_stderr, redirect_stdout
import io
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from collection import Collection, cid, encode, validate
import public_graph as client


class ReaderTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.out = self.root / "download"
        self.data = "café".encode()
        obj = dict(kind="file", label="hello", format="text", sources=[],
                   size=len(self.data), hash=cid(self.data))
        self.item = dict(object=obj, id=validate(obj), text=self.data.decode(), seq=8)
        env = patch.dict(os.environ, {}, clear=True)
        env.start()
        self.addCleanup(env.stop)

    def test_destination_and_cursor_oracle(self):
        page = dict(items=[self.item], next=8)
        with patch("public_graph.fetch", return_value=encode(page)) as get:
            with redirect_stdout(io.StringIO()) as out:
                client.main(["room", "chat"])
            get.assert_called_once_with(client.PUBLIC, {"room": "chat"})
            self.assertEqual(json.loads(out.getvalue()), page)
            target = "https://other.example/api"
            with redirect_stdout(io.StringIO()):
                client.main(["--endpoint", target, "room", "forum", "--before=9"])
            get.assert_called_with(target, {"room": "forum", "before": 9})

    def test_zero_requests_for_explicit_peers_or_invalid_arguments(self):
        with patch("public_graph.fetch") as get, redirect_stderr(io.StringIO()):
            for args in (["--peer", "abc"], ["--iroh", "abc"], ["--dns", "example.org"],
                         ["--endpoint="], ["--endpoint=http://other.example"],
                         ["--endpoint=https://other.example/?room=x"], ["--end", "https://x"]):
                with self.assertRaises(SystemExit):
                    client.main([*args, "room", "chat"])
            for name in ("ID_DNS", "ID_PEER", "ID_IROH_ID", "ID_GRAPH_ENDPOINT"):
                with patch.dict(os.environ, {name: ""}), self.assertRaises(SystemExit):
                    client.main(["room", "chat"])
            with self.assertRaises(SystemExit):
                client.main(["room", "forum", "--before", "0"])
            get.assert_not_called()

    def test_descriptor_and_content_digest_oracles(self):
        with patch("public_graph.fetch", return_value=encode(self.item)):
            with self.assertRaises(ValueError):
                client.main(["get", cid(b"other")])
        for field in ({"id": cid(b"other")}, {"text": "wrong"}):
            with self.assertRaises(ValueError):
                client.check_item(self.item | field)
        client.check_item(dict(object={"kind": "pack"}, id=cid(b"pin")))
        cmd = ["blob", self.item["id"], str(self.out)]
        with patch("public_graph.fetch", side_effect=[encode(self.item), b"wrong"]):
            with self.assertRaises(ValueError):
                client.main(cmd)
            self.assertFalse(self.out.exists())
        with patch("public_graph.fetch", side_effect=[encode(self.item), self.data]):
            client.main(cmd)
            self.assertEqual(self.out.read_bytes(), self.data)

    def test_local_codec_is_pack_oracle_for_pin_mode_and_payload(self):
        file = self.root / "src"
        file.write_bytes(self.data)
        refs, full = self.root / "refs", self.root / "full"
        with closing(Collection(self.root / "sender")) as c:
            item = c.add(file)
            c.link(item, "copy", item)
            c.pack(refs)
            c.pack(full, full=True)
        pin = cid(refs.read_bytes())
        data = full.read_bytes()
        for incoming, expected, mode in (
            (data, cid(b"wrong"), True), (data, pin, False),
            (refs.read_bytes(), pin, True), (data[:-1] + b"!", pin, True),
        ):
            with self.assertRaises(ValueError):
                client.save_pack(incoming, expected, mode, self.out)
            self.assertFalse(self.out.exists())
        for mode, source in ((False, refs), (True, full)):
            dest = self.root / ("verified-" + source.name)
            with patch("public_graph.fetch", return_value=source.read_bytes()) as get:
                client.main(["pack", pin, str(dest)] + (["--full"] if mode else []))
                get.assert_called_once_with(client.PUBLIC, {"pack": pin, "full": int(mode)})
            self.assertEqual(dest.read_bytes(), source.read_bytes())
            # Existing dest (#23763): exclusive_output refuses with
            # ValueError since #23639, never a leaked FileExistsError.
            with self.assertRaises(ValueError):
                client.save_pack(data, pin, True, dest)
            self.assertEqual(dest.read_bytes(), source.read_bytes())

    def test_check_item_refuses_extra_keys_and_malformed_seq(self):
        # Oracle (#23494): server items carry exactly object/id plus
        # optional text/seq; seq is a cursor in 1..2**53-1.
        client.check_item(self.item)
        client.check_item({k: v for k, v in self.item.items() if k != "seq"})
        for bad in (self.item | {"evil": 1}, {**self.item, 1: 2},
                    self.item | {"seq": "8"}, self.item | {"seq": True},
                    self.item | {"seq": 0}, self.item | {"seq": -1},
                    self.item | {"seq": 1.5}, self.item | {"seq": 2**53},
                    {k: v for k, v in self.item.items() if k != "id"},
                    dict(object={"kind": "pack", "evil": 1}, id=cid(b"pin")),
                    dict(object={"kind": "pack"}, id=cid(b"pin"), extra=1),
                    dict(object={"kind": "pack"}, id=cid(b"pin"), seq="x")):
            with self.assertRaises(ValueError):
                client.check_item(bad)

    def test_fetch_refuses_malformed_arguments_before_network(self):
        # Oracle (#23459): fetch validates endpoint/params itself and
        # never opens a connection for malformed input.
        with patch("public_graph.build_opener") as opener:
            for endpoint, params in (
                (123, {}), (None, {}), ("", {}), ("http://other.example/api", {}),
                ("https://user@other.example/api", {}),
                ("https://other.example/api?room=x", {}),
                ("https://other.example:0/api", {}),
                (client.PUBLIC, "room=chat"), (client.PUBLIC, 123),
                (client.PUBLIC, None), (client.PUBLIC, {123: "chat"}),
                (client.PUBLIC, {"room": True}), (client.PUBLIC, {"room": 1.5}),
                (client.PUBLIC, {"": "chat"}),
            ):
                with self.assertRaises(ValueError):
                    client.fetch(endpoint, params)
            opener.assert_not_called()

    def test_fetch_refuses_unbounded_endpoint_and_params(self):
        # Oracle (#23633): endpoint/param lengths, param count and
        # integer magnitude are capped before encoding or any network
        # work; a maximal legitimate request still goes through.
        with patch("public_graph.build_opener") as opener:
            for endpoint, params in (
                ("https://other.example/" + "a" * client.MAX_ENDPOINT, {}),
                (client.PUBLIC, {f"k{i}": "v" for i in range(client.MAX_PARAMS + 1)}),
                (client.PUBLIC, {"k" * (client.MAX_PARAM_KEY + 1): "v"}),
                (client.PUBLIC, {"id": "a" * (client.MAX_PARAM_VALUE + 1)}),
                (client.PUBLIC, {"before": client.MAX_PARAM_INT + 1}),
                (client.PUBLIC, {"before": -client.MAX_PARAM_INT - 1}),
                (client.PUBLIC, {"before": 10**5000}),
            ):
                with self.assertRaises(ValueError):
                    client.fetch(endpoint, params)
            opener.assert_not_called()
        response = io.BytesIO(b"ok")
        response.status = 200
        with patch("public_graph.build_opener") as opener:
            opener.return_value.open.return_value.__enter__.return_value = response
            params = {"room": "chat", "before": client.MAX_PARAM_INT}
            self.assertEqual(client.fetch(client.PUBLIC, params), b"ok")
            opener.return_value.open.assert_called_once()

    def test_fetch_refuses_misshapen_param_keys_before_network(self):
        # Oracle (#23714): padded, internal-space and control/NUL param
        # keys fail closed before any network work, never sent as
        # silently-ignored lookalike keys.
        with patch("public_graph.build_opener") as opener:
            for key in (" room", "room ", "ro om", "ro\x00om", "room\x01"):
                with self.subTest(key=key), self.assertRaises(ValueError):
                    client.fetch(client.PUBLIC, {key: "chat"})
            opener.assert_not_called()

    def test_surrogates_and_malformed_argv_refused(self):
        # Oracle: unencodable text fails closed with ValueError before
        # network/file work; malformed argv is a usage error, never a
        # TypeError leak from argparse internals.
        with patch("public_graph.build_opener") as opener:
            for endpoint, params in (
                (client.PUBLIC, {"id": "\ud800"}),
                (client.PUBLIC, {"\ud800": "chat"}),
                (client.PUBLIC, {"  ": "chat"}),
                ("https://\ud800.example/api", {}),
            ):
                with self.assertRaises(ValueError):
                    client.fetch(endpoint, params)
            opener.assert_not_called()
        item = dict(self.item, text="hell\ud800")
        with self.assertRaises(ValueError):
            client.check_item(item)
        with self.assertRaises(ValueError):
            client.save_pack(b"hello", cid(b"pin"), False, "out\ud800.pack")
        for argv in ([123], [b"room", b"chat"], "room chat", 123):
            with self.assertRaises(SystemExit):
                with redirect_stderr(io.StringIO()):
                    client.arguments(argv)

    def test_save_pack_refuses_malformed_arguments_before_work(self):
        pin = cid(b"pin")
        for data, pin_arg, full, output in (
            ("hello", pin, False, self.out), (b"hello", pin, "false", self.out),
            (b"hello", pin, 1, self.out), (b"hello", "badpin", False, self.out),
            (b"hello", pin, False, 123), (b"hello", pin, False, ""),
        ):
            with self.assertRaises(ValueError):
                client.save_pack(data, pin_arg, full, output)
            self.assertFalse(self.out.exists())
