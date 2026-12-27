"""Isolated fixtures for the FlyMail integration suites."""
import datetime
import ipaddress
import os
import pathlib
import sys
import tempfile
import urllib.request
from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization as ser
from cryptography.hazmat.primitives.asymmetric import rsa
from cryptography.x509.oid import NameOID

def cert(name, parent=None, signing=None):
    k = rsa.generate_private_key(public_exponent=65537, key_size=2048)
    n = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, name)])
    t = datetime.datetime.now(datetime.timezone.utc)
    c = (x509.CertificateBuilder().subject_name(n).issuer_name(parent.subject if parent else n)
         .serial_number(x509.random_serial_number()).public_key(k.public_key())
         .not_valid_before(t-datetime.timedelta(days=1)).not_valid_after(t+datetime.timedelta(days=1))
         .add_extension(x509.BasicConstraints(ca=not parent, path_length=None), True)
         .add_extension(x509.SubjectAlternativeName([x509.DNSName(name), x509.IPAddress(ipaddress.ip_address("127.0.0.1"))]), False)
         .add_extension(x509.SubjectKeyIdentifier.from_public_key(k.public_key()),False)
         .add_extension(x509.AuthorityKeyIdentifier.from_issuer_public_key((signing or k).public_key()),False)
         .add_extension(x509.KeyUsage(True,False,True,False,False,not parent,not parent,False,False),True)
         .sign(signing or k, hashes.SHA256()))
    return c,k


def setup():
    if not __debug__:
        raise RuntimeError("Run without Python optimization so assertions are enabled")
    os.environ.pop("CREDENTIALS_DIRECTORY", None)
    urllib.request.install_opener(urllib.request.build_opener(urllib.request.ProxyHandler({})))
    exe = pathlib.Path(sys.argv[1]).resolve()
    tmp = tempfile.TemporaryDirectory()
    root = pathlib.Path(tmp.name)
    ca,ck = cert("Test")
    leaf,key = cert("localhost",ca,ck)
    (root/"ca.pem").write_bytes(ca.public_bytes(ser.Encoding.PEM))
    (root/"fullchain.pem").write_bytes(leaf.public_bytes(ser.Encoding.PEM))
    (root/"key.pem").write_bytes(key.private_bytes(ser.Encoding.PEM,ser.PrivateFormat.PKCS8,ser.NoEncryption()))
    return exe, tmp, root


class Mailbox:
    """Loopback-only server in the temporary directory returned by setup()."""

    def __init__(self, exe, root, extra=""):
        import secrets
        self.exe, self.root = exe, root
        self.password = secrets.token_hex(32)
        self.token = secrets.token_hex(32)
        self.address = "me@example.test"
        (root / "postbox.conf").write_text(f"""ADDRESS={self.address}
PASSWORD={self.password}
MX=127.0.0.1:0
SUBMIT=127.0.0.1:0
POP=127.0.0.1:0
WEB_PORT=0
API_TOKEN={self.token}
API_PERMISSIONS=read,flag,send
{extra}
""")

    def __enter__(self):
        import subprocess
        self.process = subprocess.Popen(
            [self.exe], cwd=self.root, stdout=subprocess.PIPE, text=True,
            env={**os.environ, "MALLOC_ARENA_MAX": "2"})
        try:
            out = self.process.stdout
            self.mx, self.sub, self.pop = [
                int(out.readline().strip().split(":")[-1]) for _ in range(3)]
            self.url = out.readline().strip().split()[1]
            assert "Ready" in out.readline()
        except BaseException:
            self.stop()
            raise
        return self

    def stop(self):
        self.process.terminate()
        self.process.wait(timeout=10)
        self.process.stdout.close()

    def __exit__(self, *args):
        self.stop()

    def call(self, op, expected=200, **fields):
        import json
        import urllib.error
        req = urllib.request.Request(
            self.url + "/api/v1", json.dumps(dict(op=op, **fields)).encode(),
            {"Authorization": "Bearer " + self.token, "Content-Type": "application/json"})
        try:
            response = urllib.request.urlopen(req, timeout=10)
        except urllib.error.HTTPError as error:
            response = error
        with response:
            result = json.load(response)
            assert response.status == expected, (op, response.status, result)
            return result

    def inbox(self):
        import poplib
        import ssl
        ctx = ssl.create_default_context(cafile=str(self.root / "ca.pem"))
        client = poplib.POP3_SSL("127.0.0.1", self.pop, context=ctx, timeout=10)
        client.user(self.address)
        client.pass_(self.password)
        return client
