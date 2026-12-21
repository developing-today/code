#!/usr/bin/env python3
"""Check retained MQTT behavior on an isolated, loopback-only Mosquitto.

Requires mosquitto and its pub/sub utilities. Uses synthetic messages and no
device credentials. It is a wire-level witness, not an ID bridge integration.
"""
from contextlib import contextmanager
import os
import pwd
from pathlib import Path
import socket
import subprocess
import tempfile
import time


HOST = "127.0.0.1"
PREFIX = "id-test/world/device"
MANIFEST = '{"protocol":"id.device.v1","fixture":"manifest"}'
WANTS = '{"protocol":"id.device.v1","fixture":"one-shot"}'


def choose_port() -> int:
    with socket.socket() as sock:
        sock.bind((HOST, 0))
        return sock.getsockname()[1]


def main() -> None:
    port = choose_port()
    common = ["-h", HOST, "-p", str(port), "-V", "mqttv311"]
    env = {**os.environ, "LC_ALL": "C"}

    def mqtt(program, *args, check=True):
        return subprocess.run(
            [program, *common, *args], env=env, text=True, capture_output=True,
            check=check, timeout=5,
        )

    @contextmanager
    def broker_process(config):
        with subprocess.Popen(["mosquitto", "-c", str(config)],
                              stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL) as broker:
            try:
                deadline = time.monotonic() + 8
                while True:
                    if broker.poll() is not None:
                        raise RuntimeError("isolated broker did not start")
                    probe = mqtt("mosquitto_pub", "-t", f"{PREFIX}/probe", "-n", "-q", "1", check=False)
                    if probe.returncode == 0:
                        break
                    if time.monotonic() >= deadline:
                        raise RuntimeError("isolated broker did not answer")
                    time.sleep(0.1)
                yield broker
            finally:
                if broker.poll() is None:
                    broker.terminate()
                    try:
                        broker.wait(timeout=3)
                    except subprocess.TimeoutExpired:
                        broker.kill()
                        broker.wait()

    with tempfile.TemporaryDirectory(prefix="id-mqtt-retention-") as scratch:
        root = Path(scratch)
        store = root / "state"
        store.mkdir(mode=0o700)
        user_config = ""
        if os.geteuid() == 0:
            # Container runners may start as root; run just the isolated
            # broker as nobody and give it only its synthetic temp directory.
            identity = pwd.getpwnam("nobody")
            root.chmod(0o711)
            os.chown(store, identity.pw_uid, identity.pw_gid)
            user_config = "user nobody\n"
        config = root / "broker.conf"
        config.write_text(
            f"listener {port} {HOST}\nallow_anonymous true\npersistence true\n"
            f"persistence_location {store}/\nautosave_interval 0\n{user_config}",
            encoding="ascii",
        )
        with broker_process(config) as first:
            manifest_topic = f"{PREFIX}/manifest"
            wants_topic = f"{PREFIX}/wants"
            mqtt("mosquitto_pub", "-t", manifest_topic, "-m", MANIFEST, "-q", "1", "-r")
            mqtt("mosquitto_pub", "-t", wants_topic, "-m", WANTS, "-q", "1")
            retained = mqtt("mosquitto_sub", "-t", manifest_topic, "-C", "1", "-W", "2", "-F", "%t %r %p")
            if retained.stdout.strip() != f"{manifest_topic} 1 {MANIFEST}":
                raise RuntimeError("late subscriber did not receive the retained manifest")
            absent = mqtt("mosquitto_sub", "-t", wants_topic, "-C", "1", "-W", "2", check=False)
            if absent.returncode == 0 or absent.stdout or "Timed out" not in absent.stderr:
                raise RuntimeError("late subscriber did not cleanly time out on one-shot wants")
            # Positive control: the same late subscriber and wants topic
            # receive a controlled retained message when explicitly requested.
            mqtt("mosquitto_pub", "-t", wants_topic, "-m", WANTS, "-q", "1", "-r")
            control = mqtt("mosquitto_sub", "-t", wants_topic, "-C", "1", "-W", "2", "-F", "%t %r %p")
            if control.stdout.strip() != f"{wants_topic} 1 {WANTS}":
                raise RuntimeError("positive control did not receive retained wants")
            # An empty retained publication removes only that topic's
            # retained value. Check a new subscriber, not a live echo.
            mqtt("mosquitto_pub", "-t", manifest_topic, "-n", "-q", "1", "-r")
            cleared = mqtt("mosquitto_sub", "-t", manifest_topic, "-C", "1", "-W", "2", check=False)
            if cleared.returncode == 0 or cleared.stdout or "Timed out" not in cleared.stderr:
                raise RuntimeError("cleared manifest was still offered to a late subscriber")
            unchanged = mqtt("mosquitto_sub", "-t", wants_topic, "-C", "1", "-W", "2", "-F", "%t %r %p")
            if unchanged.stdout.strip() != f"{wants_topic} 1 {WANTS}":
                raise RuntimeError("clearing a manifest changed the neighboring retained record")

            replacement = '{"protocol":"id.device.v1","fixture":"replacement"}'
            mqtt("mosquitto_pub", "-t", manifest_topic, "-m", replacement, "-q", "1", "-r")
            fresh = mqtt("mosquitto_sub", "-t", manifest_topic, "-C", "1", "-W", "2", "-F", "%t %r %p")
            if fresh.stdout.strip() != f"{manifest_topic} 1 {replacement}":
                raise RuntimeError("late subscriber did not receive the replacement manifest")
            print("ID_MQTT_LOOPBACK_MANIFEST_CLEAR_OK")
            print("ID_MQTT_LOOPBACK_RETENTION_OK")

            # Clear the neighbor after verifying it was unaffected by the
            # manifest operation. A clean restart should not resurrect it.
            mqtt("mosquitto_pub", "-t", wants_topic, "-n", "-q", "1", "-r")
            mqtt("mosquitto_pub", "-t", f"{PREFIX}/transient", "-m", WANTS, "-q", "1")
        if first.returncode != 0 or not (store / "mosquitto.db").is_file():
            raise RuntimeError("isolated broker did not complete its graceful persistence save")

        with broker_process(config):
            restored = mqtt("mosquitto_sub", "-t", manifest_topic, "-C", "1", "-W", "2", "-F", "%t %r %p")
            if restored.stdout.strip() != f"{manifest_topic} 1 {replacement}":
                raise RuntimeError("replacement retained manifest did not survive the restart")
            for absent_topic in (wants_topic, f"{PREFIX}/transient"):
                absent = mqtt("mosquitto_sub", "-t", absent_topic, "-C", "1", "-W", "2", check=False)
                if absent.returncode == 0 or absent.stdout or "Timed out" not in absent.stderr:
                    raise RuntimeError("cleared or transient message was offered after restart")
        print("ID_MQTT_LOOPBACK_RESTART_OK")


if __name__ == "__main__":
    main()
