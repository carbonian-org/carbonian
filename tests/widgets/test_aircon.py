"""widget-aircon against a fake ThinQ Connect server (no LG account, no network, no compositor)."""
import http.server
import importlib.machinery
import importlib.util
import json
import os
import pathlib
import re
import sys
import tempfile
import threading
import unittest
from unittest import mock

REPO = pathlib.Path(__file__).resolve().parents[2]
WIDGET = REPO / 'branding' / 'carbonian-theme' / 'usr' / 'lib' / 'carbonian' / 'widget-aircon'
sys.dont_write_bytecode = True

AC = {'deviceId': 'ac-1', 'deviceInfo': {'deviceType': 'DEVICE_AIR_CONDITIONER', 'modelName': 'S4-W12JA3AA',
                                         'alias': 'Bedroom'}}
FRIDGE = {'deviceId': 'fr-1', 'deviceInfo': {'deviceType': 'DEVICE_REFRIGERATOR', 'alias': 'Kitchen'}}
PROFILE = {'property': {
    'airConJobMode': {'currentJobMode': {'type': 'enum', 'mode': ['r', 'w'],
                                         'value': {'r': ['COOL', 'AIR_DRY', 'FAN'], 'w': ['COOL', 'AIR_DRY', 'FAN']}}},
    'airFlow': {'windStrength': {'type': 'enum', 'mode': ['r', 'w'],
                                 'value': {'r': ['LOW', 'MID', 'HIGH', 'AUTO'], 'w': ['LOW', 'MID', 'HIGH', 'AUTO']}}}}}


def state(on=True, units=True):
    s = {'airConJobMode': {'currentJobMode': 'COOL'},
         'operation': {'airConOperationMode': 'POWER_ON' if on else 'POWER_OFF'},
         'airFlow': {'windStrength': 'AUTO'}}
    if units:
        s['temperatureInUnits'] = [{'currentTemperature': 80, 'targetTemperature': 73, 'unit': 'F'},
                                   {'currentTemperature': 27.5, 'targetTemperature': 23, 'unit': 'C'}]
    else:
        s['temperature'] = {'currentTemperature': 27.5, 'targetTemperature': 23, 'unit': 'C'}
    return s


class FakeThinQ(http.server.BaseHTTPRequestHandler):
    """Answers as api-*.lgthinq.com does: {"response": ...}, or {"error": {"code", "message"}} with a 4xx."""
    calls, state, fail = [], state(), None

    def reply(self, code, body):
        data = json.dumps(body).encode()
        self.send_response(code)
        self.send_header('Content-Type', 'application/json')
        self.send_header('Content-Length', str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def handle_one(self, method):
        n = int(self.headers.get('Content-Length') or 0)
        body = json.loads(self.rfile.read(n)) if n else None
        FakeThinQ.calls.append((method, self.path, self.headers, body))
        if FakeThinQ.fail:
            return self.reply(401, {'error': {'code': FakeThinQ.fail, 'message': 'nope'}})
        if self.path == '/devices':
            return self.reply(200, {'response': [FRIDGE, AC]})
        if self.path == '/devices/ac-1/profile':
            return self.reply(200, {'response': PROFILE})
        if self.path == '/devices/ac-1/state':
            return self.reply(200, {'response': FakeThinQ.state})
        if self.path == '/devices/ac-1/control':
            return self.reply(200, {'response': {}})
        self.reply(404, {'error': {'code': '1205', 'message': 'no device'}})

    def do_GET(self):
        self.handle_one('GET')

    def do_POST(self):
        self.handle_one('POST')

    def log_message(self, *a):
        pass


def load_widget():
    loader = importlib.machinery.SourceFileLoader('widget_aircon', str(WIDGET))
    spec = importlib.util.spec_from_loader('widget_aircon', loader)
    mod = importlib.util.module_from_spec(spec)
    loader.exec_module(mod)
    return mod


def plain(lines):
    return re.sub(r'\033\[[0-9;?]*[A-Za-z]', '', '\n'.join(lines))


class AirconTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.srv = http.server.ThreadingHTTPServer(('127.0.0.1', 0), FakeThinQ)
        threading.Thread(target=cls.srv.serve_forever, daemon=True).start()

    @classmethod
    def tearDownClass(cls):
        cls.srv.shutdown()
        cls.srv.server_close()

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        env = {'XDG_CONFIG_HOME': os.path.join(self.tmp.name, 'config'),
               'XDG_STATE_HOME': os.path.join(self.tmp.name, 'state')}
        self.env = mock.patch.dict(os.environ, env)
        self.env.start()
        self.w = load_widget()
        self.w.CONF_FILES = [os.path.join(env['XDG_CONFIG_HOME'], 'carbonian', 'aircon.conf')]
        FakeThinQ.calls, FakeThinQ.state, FakeThinQ.fail = [], state(), None
        os.makedirs(os.path.join(env['XDG_CONFIG_HOME'], 'carbonian'))
        base = f'http://127.0.0.1:{self.srv.server_address[1]}/'
        real_init = self.w.ThinQ.__init__

        def init(api, pat, country):
            real_init(api, pat, country)
            self.region_base, api.base = api.base, base
        self.patch = mock.patch.object(self.w.ThinQ, '__init__', init)
        self.patch.start()

    def tearDown(self):
        self.patch.stop()
        self.env.stop()
        self.tmp.cleanup()

    def write_token(self, mode=0o600):
        with open(self.w.TOKEN_FILE, 'w') as f:
            f.write('pat-secret\n')
        os.chmod(self.w.TOKEN_FILE, mode)

    def unit(self):
        u = self.w.Unit(self.w.ThinQ(self.w.token(), 'BR'), self.w.config())
        u.refresh()
        return u

    def test_headers_and_region(self):
        self.write_token()
        u = self.unit()
        self.assertEqual(self.region_base, 'https://api-aic.lgthinq.com/')
        _, path, h, _ = FakeThinQ.calls[0]
        self.assertEqual(path, '/devices')
        self.assertEqual(h['Authorization'], 'Bearer pat-secret')
        self.assertEqual(h['x-country'], 'BR')
        self.assertEqual(h['x-service-phase'], 'OP')
        self.assertEqual(h['x-api-key'], self.w.API_KEY)
        self.assertTrue(h['x-client-id'])
        self.assertEqual(u.id, 'ac-1')   # the fridge is skipped
        self.assertEqual((u.on, u.mode, u.fan, u.room, u.target), (True, 'COOL', 'AUTO', 27.5, 23))
        self.assertEqual(u.modes, ['COOL', 'AIR_DRY', 'FAN'])

    def test_client_id_is_kept(self):
        first = self.w.client_id()
        self.assertEqual(self.w.client_id(), first)

    def test_regions(self):
        for country, region in (('KR', 'kic'), ('US', 'aic'), ('PT', 'eic')):
            self.write_token()
            self.w.ThinQ('x', country)
            self.assertEqual(self.region_base, f'https://api-{region}.lgthinq.com/')

    def test_controls(self):
        self.write_token()
        u = self.unit()
        u.set_power(False)
        u.set_target(21)
        u.set_mode('air_dry')
        u.set_fan('high')
        posts = [(c[1], c[2].get('x-conditional-control'), c[3]) for c in FakeThinQ.calls if c[0] == 'POST']
        self.assertEqual(posts, [
            ('/devices/ac-1/control', 'true', {'operation': {'airConOperationMode': 'POWER_OFF'}}),
            ('/devices/ac-1/control', 'true', {'temperatureInUnits': {'targetTemperature': 21, 'unit': 'C'}}),
            ('/devices/ac-1/control', 'true', {'airConJobMode': {'currentJobMode': 'AIR_DRY'}}),
            ('/devices/ac-1/control', 'true', {'airFlow': {'windStrength': 'HIGH'}}),
        ])
        with self.assertRaisesRegex(self.w.ThinQError, 'modes: cool air_dry fan'):
            u.set_mode('heat')

    def test_older_units_use_temperature(self):
        FakeThinQ.state = state(units=False)
        self.write_token()
        u = self.unit()
        self.assertEqual((u.room, u.target), (27.5, 23))
        u.set_target(25)
        self.assertEqual(FakeThinQ.calls[-1][3], {'temperature': {'targetTemperature': 25, 'unit': 'C'}})

    def test_device_by_alias(self):
        self.write_token()
        with open(self.w.CONF_FILES[0], 'w') as f:
            f.write('#refresh 60s\ndevice bedroom\n')
        self.assertEqual(self.unit().id, 'ac-1')
        with open(self.w.CONF_FILES[0], 'w') as f:
            f.write('device living room\n')
        with self.assertRaisesRegex(self.w.ThinQError, 'no air conditioner named living room'):
            self.unit()

    def test_config(self):
        with open(self.w.CONF_FILES[0], 'w') as f:
            f.write('refresh 2m\ncountry us\nbogus 1\n')
        c = self.w.config()
        self.assertEqual((c['refresh'], c['country'], c['device']), (120.0, 'US', ''))
        with open(self.w.CONF_FILES[0], 'w') as f:
            f.write('refresh 1s\n')
        self.assertEqual(self.w.config()['refresh'], 15.0)   # never below 15 s
        with open(self.w.CONF_FILES[0], 'w') as f:
            f.write('refresh soon\n')
        self.assertEqual(self.w.config()['refresh'], 60.0)   # a bad value is ignored

    def test_errors(self):
        self.write_token()
        FakeThinQ.fail = '1103'
        with self.assertRaisesRegex(self.w.ThinQError, 'the token is not valid'):
            self.unit()
        FakeThinQ.fail = '9999'
        with self.assertRaisesRegex(self.w.ThinQError, r'nope \(9999\)'):
            self.unit()

    def test_offline(self):
        self.write_token()
        api = self.w.ThinQ('x', 'BR')
        api.base = 'http://127.0.0.1:9/'
        with self.assertRaisesRegex(self.w.ThinQError, 'offline'):
            api.devices()

    def test_token(self):
        self.assertIsNone(self.w.token())
        self.write_token(0o644)
        with self.assertRaisesRegex(self.w.ThinQError, 'chmod 600'):
            self.w.token()

    def test_widget_without_token_asks_nothing(self):
        w = self.w.Widget(self.w.config())
        w.load()
        self.assertIn('No token', plain(w.lines()))
        self.assertEqual(FakeThinQ.calls, [])

    def test_widget_draws_and_debounces(self):
        self.write_token()
        w = self.w.Widget(self.w.config())
        w.load()
        text = plain(w.lines())
        self.assertIn('Bedroom', text)
        self.assertIn('● on', text)
        self.assertIn('room 27.5°', text)
        self.assertIn('cool', text)
        for _ in range(3):
            w.key('+')
        w.key('-')
        self.assertEqual(w.pending, 25)   # 23 + 3 - 1, nothing sent yet
        self.assertFalse([c for c in FakeThinQ.calls if c[0] == 'POST'])
        FakeThinQ.state = state(on=False)
        w.load()
        self.assertIn('○ off', plain(w.lines()))

    def test_command_line(self):
        self.write_token()
        with mock.patch('sys.stdout') as out:
            self.w.command(['status'])
        self.assertIn('Bedroom: on, cool, 23°C, fan auto, room 27.5°C', ''.join(c.args[0] for c in out.write.call_args_list))
        with mock.patch('sys.stdout'):
            self.w.command(['temp', '22'])
        self.assertEqual(FakeThinQ.calls[-1][3], {'temperatureInUnits': {'targetTemperature': 22, 'unit': 'C'}})


if __name__ == '__main__':
    unittest.main()
