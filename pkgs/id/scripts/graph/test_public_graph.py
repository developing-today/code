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

    def test_activity_preview_boundaries(self):
        card = dict(id=self.item["id"], seq=8, actor="u-"+"f"*64, room="maps",
                    created=100, text="Hello", image=self.item["id"])
        page = dict(items=[card], next=5)
        with patch("public_graph.fetch", return_value=encode(page)) as get:
            with redirect_stdout(io.StringIO()) as out:
                client.main(["feed", "room", "--room=maps", "--before=10", "--limit=4"])
            get.assert_called_once_with(client.PUBLIC, dict(feed="room", room="maps", before=10, limit=4))
            self.assertEqual(json.loads(out.getvalue()), page)
            get.return_value = encode(dict(items=[], next=20))
            with redirect_stdout(io.StringIO()):
                client.main(["feed", "recent", "--after=15"])
            for bad in [dict(card, seq=0), dict(card, seq=True), dict(card, room="forum"),
                        dict(card, text="x"*322), dict(card, actor="someone"), dict(card, quote="bad")]:
                get.return_value = encode(dict(items=[bad], next=None))
                with self.assertRaises(ValueError):
                    client.main(["feed", "room", "--room=maps"])
            get.return_value = encode(dict(items=[card], next=8))
            with self.assertRaises(ValueError):
                client.main(["feed", "recent", "--after=8"])
            get.return_value = encode(dict(items=[], next=9))
            with self.assertRaises(ValueError):
                client.main(["feed", "recent", "--before=9"])
        with patch("public_graph.fetch") as get, redirect_stderr(io.StringIO()):
            for argv in [["feed", "room"], ["feed", "recent", "--limit=51"],
                         ["feed", "chat", "--room=forum"], ["--peer=", "feed", "recent"]]:
                with self.assertRaises(SystemExit):
                    client.main(argv)
            get.assert_not_called()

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

    def test_room_filter_and_cursor_oracle(self):
        # Oracle: these are the exact Worker parameters and event shapes.
        root = dict(self.item, actor="u-" + "a"*64, created=1797022215000, hasReplies=True)
        obj = dict(root["object"], label="answer")
        reply = dict(root, seq=10, object=obj, id=validate(obj), replyTo=root["id"],
                     hasReplies=False)
        for argv, query, page in (
            (["--topics", "--before", "9"], dict(topics=1, before=9), dict(items=[root])),
            (["--thread", root["id"], "--after", "8"],
             dict(thread=root["id"], after=8), dict(parent=root, items=[reply])),
            (["--after", "7"], dict(after=7), dict(items=[root, reply])),
        ):
            with patch("public_graph.fetch", return_value=encode(page)) as get:
                with redirect_stdout(io.StringIO()) as out:
                    client.main(["room", "forum", *argv])
                get.assert_called_once_with(client.PUBLIC, dict(room="forum", **query))
                self.assertEqual(json.loads(out.getvalue()), page)
        for argv, bad in (
            (["--thread", root["id"]], dict(items=[])),
            (["--thread", root["id"]], dict(parent=reply, items=[])),
            (["--thread", root["id"]], dict(parent=root, items=[root])),
            (["--topics"], dict(items=[reply])),
            (["--after", "7"], dict(items=[reply, root])),
            (["--after", "8"], dict(items=[root])),
            (["--before", "8"], dict(items=[root])),
        ):
            with patch("public_graph.fetch", return_value=encode(bad)):
                with self.assertRaises(ValueError):
                    client.main(["room", "forum", *argv])

    def test_invalid_filters_never_reach_network(self):
        # Oracle: every rejected selector leaves the transport untouched.
        with patch("public_graph.fetch") as get, redirect_stderr(io.StringIO()):
            for args in (["--topics", "--thread", self.item["id"]],
                         ["--thread", "invalid"], ["--thread="], ["--thr", self.item["id"]],
                         ["--after", "8", "--before", "12"], ["--after", "0"],
                         ["--after", "1_0"], ["--after", str(2**53)]):
                with self.subTest(args=args), self.assertRaises(SystemExit):
                    client.main(["room", "forum", *args])
            get.assert_not_called()

    def test_server_event_shape_oracle(self):
        # Oracle: accept real collection cards without accepting arbitrary metadata.
        card = dict(kind="pack", label="2 objects", size=260)
        client.check_item(dict(object=card, id=cid(b"pin")))
        for bad in (dict(actor="fake"), dict(created=True), dict(replyTo="garbage"),
                    dict(hasReplies=1), dict(object=card | {"size": False}),
                    dict(object=card | {"extra": 1}), dict(object=card | {"label": ""})):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                client.check_item(dict(object=card, id=cid(b"pin")) | bad)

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
        # Oracle (#23494): server items carry only documented fields.
        # seq is an exact integer cursor in 1..2**53-1.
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
            request = opener.return_value.open.call_args.args[0]
            self.assertEqual(request.full_url, client.PUBLIC + "?room=chat&before=" + str(client.MAX_PARAM_INT))
            self.assertEqual(request.get_header("Accept"), "application/json")
            self.assertTrue(request.get_header("User-agent").startswith("ID-Public-Graph/"))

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
