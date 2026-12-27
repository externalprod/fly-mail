"""Import, persistence, SMTP trace, replies and quota regressions for 1.2.1."""
import base64
import smtplib
import subprocess
import socket
import ssl
from concurrent.futures import ThreadPoolExecutor
from email import policy
from email.parser import BytesParser
from test_support import Mailbox, setup

exe, tmp, root = setup()
mail = root / "mail"
mail.mkdir()
original = (b"From: Team <sender@example.test>\r\n"
            b"Reply-To: Help <me+help@example.test>, me+desk@example.test\r\n"
            b"To: list@example.test\r\n"
            b"References: <root@example.test>\r\nMessage-ID: <first@example.test>\r\n"
            b"Subject: Receipt\r\n\r\nDetails\r\n")
receipt = mail / "receipt.eml"
receipt.write_bytes(original)
flags = mail / "receipt.flags"
flags.write_bytes(b"\x02")
other = mail / "Письмо 2.eml"
other.write_bytes(b"From: other@example.test\r\nSubject: Other\n\nSecond")


def import_checks():
    Mailbox(exe, root)
    result = subprocess.run([exe], cwd=root, capture_output=True, timeout=10)
    assert result.returncode and b"IMPORT_MAIL" in result.stderr
    assert not (mail / "owner").exists()
    # Reject incompatible EML before binding this directory or altering its contents.
    invalid = mail / "oversize.eml"
    invalid.write_bytes(b"X" * 2047 + b"\r\n")
    Mailbox(exe, root, "IMPORT_MAIL=yes")
    result = subprocess.run([exe], cwd=root, capture_output=True, timeout=10)
    assert result.returncode and b"oversized line" in result.stderr
    assert not (mail / "owner").exists()
    invalid.unlink()
    with Mailbox(exe, root, "IMPORT_MAIL=yes") as box:
        item = box.call("list", folder="star")["items"][0]
        mid = item["id"]
        assert item["received_at"] > 0 and item["subject"] == "Receipt"
        assert base64.b64decode(box.call("download", id=mid)["eml"]) == original
        assert box.call("read", id=mid)["reply_to"] == "me+help@example.test"
        assert box.call("flag", id=mid, flag="read", on=True)["flags"] == 3
        assert flags.read_bytes() == b"\x03" and receipt.read_bytes() == original
        assert not list(mail.glob("*.part"))
        second = box.call("list", q="Other")["items"][0]["id"]
        assert second != mid and box.call("read", id=second)["reply_to"] == "other@example.test"
        assert box.call("read", 400, id="receipt")["code"] == "invalid_request"
        assert box.call("read", 404, id="i-" + "0"*64)["code"] == "message_not_found"
        c = box.inbox()
        uidls = c.uidl()[1]
        assert {u.split()[1] for u in uidls} == {b"receipt", second.encode()}
        number = next(int(u.split()[0]) for u in uidls if u.endswith(b" receipt"))
        assert c.retr(number)[1][-1] == b"Details"
        wire = other.read_bytes().replace(b"\r\n", b"\n").replace(b"\n", b"\r\n") + b"\r\n"
        assert c.stat() == (2, len(original) + len(wire))
        assert c.retr(3 - number)[1][-1] == b"Second"
        assert base64.b64decode(box.call("download", id=second)["eml"]) == other.read_bytes()
        c.dele(number)
        c.close()  # No QUIT, so the import must still exist after restart.
    with Mailbox(exe, root) as box:
        assert box.call("list", folder="star")["items"][0]["id"] == mid
        assert box.call("read", id=second)["body"].strip() == "Second"
        c = box.inbox()
        assert c.uidl()[1] == uidls
        c.dele(number)
        c.quit()
        assert box.call("status")["messages"] == 1
        assert not receipt.exists() and not flags.exists()
        assert box.call("download", 404, id=mid)["code"] == "message_not_found"
        c = box.inbox()
        c.dele(1)
        c.quit()
    print("EML import, flags, restart and POP3 checks passed")


def smtp_checks():
    with Mailbox(exe, root) as box:
        with smtplib.SMTP("127.0.0.1", box.mx, timeout=10) as smtp:
            smtp.ehlo("sender.example.test")
            smtp.sendmail("bounce@example.test", "me+shop@example.test", original)
            assert smtp.mail("")[0] == 250
            assert smtp.rcpt("postmaster@other.test")[0] == 550
            assert smtp.rcpt("PostMASTER@example.test")[0] == 250
            assert smtp.data(b"Subject: Service\r\n\r\nBounce\r\n")[0] == 250
            assert smtp.mail("")[0] == 250
            assert smtp.docmd("RCPT", "TO:<Postmaster>")[0] == 250
            assert smtp.data(b"Return-Path: <obsolete@example.test>\r\n\tcontinued\r\n"
                             b"Subject: Bare\r\n\r\nReturn-Path: text\r\n")[0] == 250
        service = box.call("list", q="Service")["items"][0]
        assert service["envelope_from"] == ""
        assert service["envelope_to"].lower() == "postmaster@example.test"
        bare = box.call("list", q="Bare")["items"][0]
        raw = base64.b64decode(box.call("download", id=bare["id"])["eml"])
        assert raw.startswith(b"Return-Path: <>\r\nReceived: from sender.example.test ([127.0.0.1])")
        assert b"Delivered-To: postmaster@example.test\r\n" in raw
        assert raw.endswith(b"Subject: Bare\r\n\r\nReturn-Path: text\r\n")
        assert b"obsolete" not in raw and b"continued" not in raw
        item = box.call("list", q="Receipt")["items"][0]
        assert item["envelope_to"] == "me+shop@example.test"
        mid = item["id"]
        read = box.call("read", id=mid)
        assert read["envelope_from"] == "bounce@example.test"
        assert read["envelope_to"] == "me+shop@example.test" and read["to"] == "list@example.test"
        assert read["reply_options"] == ["me+help@example.test", "me+desk@example.test"]
        assert box.call("send", to=read["reply_options"][1], subject="Re: Receipt",
                        body="Reply", reply_to_id=mid)["ok"]
        reply = box.call("list", q="Re: Receipt")["items"][0]
        raw = base64.b64decode(box.call("download", id=reply["id"])["eml"])
        parsed = BytesParser(policy=policy.default).parsebytes(raw)
        assert parsed["To"] == "me+desk@example.test"
        assert parsed["In-Reply-To"] == "<first@example.test>"
        assert parsed["References"].split() == ["<root@example.test>", "<first@example.test>"]
        assert parsed["Message-ID"]
        assert box.call("status")["bytes"] == sum(p.stat().st_size for p in mail.glob("*.eml"))
    print("Envelope, postmaster and reply threading checks passed")


def relay_errors():
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.load_cert_chain(root / "fullchain.pem", root / "key.pem")

    def reject(code):
        conn, _ = server.accept()
        conn.settimeout(10)
        with ctx.wrap_socket(conn, server_side=True) as tls, tls.makefile("rb") as stream:
            tls.sendall(b"220 localhost\r\n")
            for cmd in stream:
                if cmd.startswith(b"EHLO"):
                    tls.sendall(b"250-localhost\r\n250 AUTH PLAIN\r\n")
                elif cmd.startswith(b"AUTH PLAIN"):
                    tls.sendall(b"235 OK\r\n")
                elif cmd.startswith(b"DATA"):
                    tls.sendall(b"354 Continue\r\n")
                    for line in stream:
                        if line == b".\r\n":
                            if code:
                                tls.sendall(f"{code} Test error\r\n".encode())
                            return
                    raise AssertionError("Unexpected end of DATA")
                else:
                    tls.sendall(b"250 OK\r\n")
            raise AssertionError("Relay closed before DATA")

    with socket.create_server(("127.0.0.1", 0)) as server, ThreadPoolExecutor(1) as pool:
        server.settimeout(10)
        config = f"""RELAY_HOST=localhost
RELAY_PORT={server.getsockname()[1]}
RELAY_USER=test
RELAY_PASSWORD=test
RELAY_CA=ca.pem"""
        with Mailbox(exe, root, config) as box:
            cases = [(451, "relay_temporary", True), (550, "relay_rejected", False),
                     (None, "delivery_unknown", False)]
            for status, code, retryable in cases:
                response = pool.submit(reject, status)
                error = box.call("send", 422, to="external@example.test", body="Test")
                response.result(timeout=12)
                assert error["code"] == code and error["retryable"] is retryable, error
    print("Temporary, permanent and ambiguous relay failures passed")


def quota_checks():
    with Mailbox(exe, root, "MAX_MESSAGES=4") as box:
        assert box.call("status")["messages"] == 4
        error = box.call("send", 409, to=box.address, body="Over quota")
        assert error["code"] == "mailbox_full" and not error["retryable"]
        with smtplib.SMTP("127.0.0.1", box.mx, timeout=10) as smtp:
            try:
                smtp.sendmail("sender@example.test", box.address, original)
            except smtplib.SMTPDataError as error:
                assert error.smtp_code == 452
            else:
                raise AssertionError("SMTP accepted mail beyond quota")
        assert box.call("status")["messages"] == 4
        c = box.inbox()
        c.dele(1)
        c.quit()
        assert box.call("send", to=box.address, body="Space recovered")["ok"]
    bad = next(mail.glob("*.eml")).with_suffix(".flags")
    bad.write_bytes(b"")
    with Mailbox(exe, root) as box:
        assert box.call("list", 503)["code"] == "storage_error"
        assert box.call("flag", 503, id=bad.stem, flag="star", on=True)["code"] == "storage_error"
        assert bad.read_bytes() == b""
    print("Quota recovery and flag I/O error checks passed")


try:
    import_checks()
    smtp_checks()
    relay_errors()
    quota_checks()
finally:
    tmp.cleanup()
