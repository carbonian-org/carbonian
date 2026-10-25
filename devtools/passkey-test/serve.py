#!/usr/bin/env python3
"""A small WebAuthn relying party for the passkey test page, on http://localhost:8765 (this machine only).

It does what a real site does: it makes the challenge, and it VERIFIES what the authenticator sends back
(origin, challenge, rpIdHash, flags, the signature with the public key it kept at registration, the counter).
Credentials are kept in memory only: restarting this server forgets them.
Uses python3-fido2 (Debian) for the checks.
"""
import json
import os
import sys
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer

from fido2.features import webauthn_json_mapping
webauthn_json_mapping.enabled = True
from fido2.server import Fido2Server  # noqa: E402
from fido2.utils import websafe_decode  # noqa: E402
from fido2.webauthn import (  # noqa: E402
    AttestedCredentialData, AuthenticationResponse, AuthenticatorAttachment, PublicKeyCredentialRpEntity,
    PublicKeyCredentialUserEntity, RegistrationResponse, ResidentKeyRequirement, UserVerificationRequirement)

PORT = 8765
ORIGIN = f'http://localhost:{PORT}'
server = Fido2Server(PublicKeyCredentialRpEntity(id='localhost', name='Passkey test'),
                     verify_origin=lambda o: o == ORIGIN, attestation='none')
creds = {}      # credential id (hex) -> {'data': AttestedCredentialData, 'user': str, 'count': int}
state = {}      # 'reg' / 'auth' -> the server's state of the call in progress


def jsonable(obj):
    """The server's option objects as plain JSON (bytes as base64url strings)."""
    from fido2.utils import websafe_encode
    if isinstance(obj, (bytes, bytearray)):
        return websafe_encode(bytes(obj))
    if isinstance(obj, dict) or hasattr(obj, 'items'):
        return {k: jsonable(v) for k, v in obj.items()}
    if isinstance(obj, (list, tuple)):
        return [jsonable(v) for v in obj]
    if hasattr(obj, 'value') and not isinstance(obj, (str, int, float, bool)):
        return obj.value
    return obj


class Handler(SimpleHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def reply(self, code, obj):
        body = json.dumps(obj).encode()
        self.send_response(code)
        self.send_header('Content-Type', 'application/json')
        self.send_header('Content-Length', str(len(body)))
        self.send_header('Cache-Control', 'no-store')
        self.end_headers()
        self.wfile.write(body)

    def body(self):
        n = int(self.headers.get('Content-Length') or 0)
        return json.loads(self.rfile.read(n) or b'{}')

    def do_GET(self):
        if self.path == '/api/credentials':
            return self.reply(200, [{'id': k[:24] + '...', 'user': v['user'], 'counter': v['count']} for k, v in creds.items()])
        return super().do_GET()

    def do_POST(self):
        try:
            return self.reply(200, self.route(self.path, self.body()))
        except Exception as e:   # what the page shows: the reason the check failed
            return self.reply(400, {'ok': False, 'error': f'{type(e).__name__}: {e}'})

    def route(self, path, req):
        if path == '/api/register/begin':
            name = req.get('user') or 'tester'
            res = {'preferred': 'preferred', 'required': 'required', 'discouraged': 'discouraged'}[req.get('resident', 'required')]
            kw = {}
            if req.get('attachment'):
                kw['authenticator_attachment'] = AuthenticatorAttachment(req['attachment'])
            options, st = server.register_begin(
                PublicKeyCredentialUserEntity(id=os.urandom(16), name=name, display_name=name),
                credentials=[v['data'] for v in creds.values()],
                resident_key_requirement=ResidentKeyRequirement(res),
                user_verification=UserVerificationRequirement(req.get('uv', 'preferred')), **kw)
            state['reg'] = (st, name)
            return jsonable(options)
        if path == '/api/register/complete':
            st, name = state.pop('reg')
            auth_data = server.register_complete(st, req)
            cd = auth_data.credential_data
            creds[cd.credential_id.hex()] = {'data': cd, 'user': name, 'count': auth_data.counter}
            return {'ok': True, 'verified': ['origin', 'challenge', 'rpIdHash', 'user presence'],
                    'credential_id': cd.credential_id.hex()[:24] + '...', 'user_verified': bool(auth_data.is_user_verified()),
                    'counter': auth_data.counter, 'public_key_alg': cd.public_key.get(3), 'aaguid': str(cd.aaguid)}
        if path == '/api/auth/begin':
            ids = [AttestedCredentialData(v['data']) for v in creds.values()] if req.get('known') else None
            options, st = server.authenticate_begin(
                ids, user_verification=UserVerificationRequirement(req.get('uv', 'preferred')))
            state['auth'] = st
            return jsonable(options)
        if path == '/api/auth/complete':
            st = state.pop('auth')
            cred = server.authenticate_complete(st, [v['data'] for v in creds.values()], req)
            resp = AuthenticationResponse.from_dict(req).response
            ad = resp.authenticator_data
            rec = creds[cred.credential_id.hex()]
            rec['count'] = ad.counter
            return {'ok': True, 'verified': ['origin', 'challenge', 'rpIdHash', 'signature (ES256, with the stored public key)'],
                    'user': rec['user'], 'credential_id': cred.credential_id.hex()[:24] + '...',
                    'user_present': bool(ad.is_user_present()), 'user_verified': bool(ad.is_user_verified()), 'counter': ad.counter}
        raise ValueError('unknown call')


if __name__ == '__main__':
    os.chdir(os.path.dirname(os.path.abspath(__file__)))
    print(f'passkey test page and relying party on {ORIGIN}', file=sys.stderr)
    ThreadingHTTPServer(('127.0.0.1', PORT), Handler).serve_forever()
