"""carbonian-home against a fake ThinQ Connect server (no LG account, no network, no compositor).
The profile and the state have the shapes a real unit gives (an LG RAC_056905_WW, 27/10/2026): targetTemperature
is read-only there, and each mode writes its own target."""
import base64
import copy
import http.server
import importlib.machinery
import importlib.util
import json
import os
import pathlib
import re
import signal
import socket
import subprocess
import sys
import urllib.parse
import urllib.request
import tempfile
import threading
import unittest
from unittest import mock

REPO = pathlib.Path(__file__).resolve().parents[2]
PROGRAM = REPO / 'branding' / 'carbonian-home' / 'usr' / 'bin' / 'carbonian-home'
sys.dont_write_bytecode = True


def device(did, alias, kind='DEVICE_AIR_CONDITIONER', model='RAC_056905_WW'):
    return {'deviceId': did, 'deviceInfo': {'deviceType': kind, 'modelName': model, 'alias': alias}}


DEVICES = [device('ac-1', 'Suíte '), device('ac-2', 'Sala'), device('ac-3', 'Sala de Jantar'),
           device('fr-1', 'Cozinha', 'DEVICE_REFRIGERATOR', 'GR-X')]


def rng(lo, hi, step):
    return {'type': 'range', 'mode': ['w'], 'value': {'w': {'max': hi, 'min': lo, 'step': step}}}


READ = {'type': 'number', 'mode': ['r']}
TARGETS = {'currentTemperature': READ, 'targetTemperature': READ, 'coolTargetTemperature': rng(18, 30, 0.5),
           'heatTargetTemperature': rng(16, 30, 0.5), 'autoTargetTemperature': rng(18, 30, 0.5)}
PROFILE = {'notification': {}, 'property': {
    'airConJobMode': {'currentJobMode': {'type': 'enum', 'mode': ['r', 'w'],
                                         'value': {'r': ['HEAT', 'FAN', 'COOL', 'AUTO', 'AIR_DRY'],
                                                   'w': ['HEAT', 'FAN', 'COOL', 'AUTO', 'AIR_DRY']}}},
    'airFlow': {'windStrength': {'type': 'enum', 'mode': ['r', 'w'],
                                 'value': {'r': ['LOW', 'MID', 'HIGH', 'AUTO'], 'w': ['LOW', 'MID', 'HIGH', 'AUTO']}}},
    'operation': {'airConOperationMode': {'type': 'enum', 'mode': ['r', 'w'],
                                          'value': {'r': ['POWER_OFF', 'POWER_ON'], 'w': ['POWER_OFF', 'POWER_ON']}}},
    'temperatureInUnits': [dict(TARGETS, unit='C'),
                           dict(TARGETS, coolTargetTemperature=rng(64, 86, 1), heatTargetTemperature=rng(60, 86, 1),
                                unit='F')],
    'temperature': dict(TARGETS, unit={'type': 'enum', 'mode': ['r'], 'value': {'r': ['C']}})}}


def state(on=True, mode='HEAT', target=25, room=27.5):
    return {'runState': {'currentState': 'NORMAL'}, 'airConJobMode': {'currentJobMode': mode},
            'operation': {'airConOperationMode': 'POWER_ON' if on else 'POWER_OFF'},
            'airFlow': {'windStrength': 'MID', 'windStrengthDetail': 'LOW_MID'},
            'temperature': {'currentTemperature': room, 'targetTemperature': target, 'unit': 'C'},
            'temperatureInUnits': [{'currentTemperature': room, 'targetTemperature': target, 'unit': 'C'},
                                   {'currentTemperature': 81, 'targetTemperature': 77, 'unit': 'F'}]}


class FakeThinQ(http.server.BaseHTTPRequestHandler):
    """Answers as api-*.lgthinq.com does: {"response": ...}, or {"error": {"code", "message"}} with a 4xx."""
    calls, states, profile, fail = [], {}, PROFILE, None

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
        m = re.fullmatch(r'/devices/(ac-\d)/(profile|state|control)', self.path)
        if self.path == '/devices':
            return self.reply(200, {'response': DEVICES})
        if m and m.group(2) == 'profile':
            return self.reply(200, {'response': FakeThinQ.profile})
        if m and m.group(2) == 'state':
            return self.reply(200, {'response': FakeThinQ.states.get(m.group(1), state())})
        if m and m.group(2) == 'control':
            return self.reply(200, {'response': {}})
        self.reply(404, {'error': {'code': '1205', 'message': 'no device'}})

    def do_GET(self):
        self.handle_one('GET')

    def do_POST(self):
        self.handle_one('POST')

    def log_message(self, *a):
        pass


def load_program():
    loader = importlib.machinery.SourceFileLoader('carbonian_home', str(PROGRAM))
    spec = importlib.util.spec_from_loader('carbonian_home', loader)
    mod = importlib.util.module_from_spec(spec)
    loader.exec_module(mod)
    return mod


def plain(lines):
    return re.sub(r'\033\[[0-9;?]*[A-Za-z]', '', '\n'.join(lines))


class HomeTest(unittest.TestCase):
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
        self.h = load_program()
        self.h.CONF_FILES = [os.path.join(env['XDG_CONFIG_HOME'], 'carbonian', 'home.conf')]
        FakeThinQ.calls, FakeThinQ.fail = [], None
        FakeThinQ.states = {'ac-1': state(), 'ac-2': state(target=30, room=28.5), 'ac-3': state(on=False, room=27)}
        FakeThinQ.profile = PROFILE
        os.makedirs(os.path.join(env['XDG_CONFIG_HOME'], 'carbonian'))
        base = f'http://127.0.0.1:{self.srv.server_address[1]}/'
        real_init = self.h.ThinQ.__init__

        def init(api, pat, country):
            real_init(api, pat, country)
            self.region_base, api.base = api.base, base
        self.patch = mock.patch.object(self.h.ThinQ, '__init__', init)
        self.patch.start()

    def tearDown(self):
        self.patch.stop()
        self.env.stop()
        self.tmp.cleanup()

    def write_token(self, mode=0o600):
        with open(self.h.TOKEN_FILE, 'w') as f:
            f.write('pat-secret\n')
        os.chmod(self.h.TOKEN_FILE, mode)

    def home(self):
        home = self.h.Home(self.h.ThinQ(self.h.token(), 'BR'))
        home.refresh()
        return home

    def posts(self):
        return [c[3] for c in FakeThinQ.calls if c[0] == 'POST']

    def run_cli(self, *args, tty=False, quiet=False):
        with mock.patch('sys.stdout') as o, mock.patch('sys.stderr') as e:
            o.isatty.return_value = e.isatty.return_value = tty   # a pipe, as a script sees it, unless tty
            try:
                self.h.command(list(args), quiet)
                code = 0
            except SystemExit as x:
                code = x.code
            out = ''.join(c.args[0] for c in o.write.call_args_list)
            err = ''.join(c.args[0] for c in e.write.call_args_list)
        return code, out, err

    # ---- the REST layer ----

    def test_headers_and_region(self):
        self.write_token()
        self.home()
        self.assertEqual(self.region_base, 'https://api-aic.lgthinq.com/')
        _, path, h, _ = FakeThinQ.calls[0]
        self.assertEqual(path, '/devices')
        self.assertEqual(h['Authorization'], 'Bearer pat-secret')
        self.assertEqual(h['x-country'], 'BR')
        self.assertEqual(h['x-service-phase'], 'OP')
        self.assertEqual(h['x-api-key'], self.h.API_KEY)
        self.assertTrue(h['x-client-id'])

    def test_regions(self):
        for country, region in (('KR', 'kic'), ('US', 'aic'), ('PT', 'eic')):
            self.h.ThinQ('x', country)
            self.assertEqual(self.region_base, f'https://api-{region}.lgthinq.com/')

    def test_client_id_is_kept(self):
        first = self.h.client_id()
        self.assertEqual(self.h.client_id(), first)

    def test_errors(self):
        self.write_token()
        FakeThinQ.fail = '1103'
        with self.assertRaisesRegex(self.h.ThinQError, 'the token is not valid'):
            self.home()
        FakeThinQ.fail = '9999'
        with self.assertRaisesRegex(self.h.ThinQError, r'nope \(9999\)'):
            self.home()

    def test_offline(self):
        api = self.h.ThinQ('x', 'BR')
        api.base = 'http://127.0.0.1:9/'
        with self.assertRaisesRegex(self.h.ThinQError, 'offline'):
            api.call('GET', 'devices')

    def test_token(self):
        self.assertIsNone(self.h.token())
        self.write_token(0o644)
        with self.assertRaisesRegex(self.h.ThinQError, 'chmod 600'):
            self.h.token()

    def test_config(self):
        with open(self.h.CONF_FILES[0], 'w') as f:
            f.write('refresh 2m\ncountry us\naircon Sala\nbogus 1\n')
        c = self.h.config()
        self.assertEqual((c['refresh'], c['country'], c['aircon']), (120.0, 'US', 'Sala'))
        with open(self.h.CONF_FILES[0], 'w') as f:
            f.write('refresh 1s\n')
        self.assertEqual(self.h.config()['refresh'], 15.0)   # never below 15 s
        with open(self.h.CONF_FILES[0], 'w') as f:
            f.write('refresh soon\n')
        self.assertEqual(self.h.config()['refresh'], 60.0)   # a bad value is ignored

    # ---- the house and its units ----

    def test_every_device_the_units_read(self):
        self.write_token()
        home = self.home()
        self.assertEqual([d.name for d in home.devices], ['Suíte', 'Sala', 'Sala de Jantar', 'Cozinha'])
        self.assertEqual([u.id for u in home.units], ['ac-1', 'ac-2', 'ac-3'])
        u = home.units[0]
        self.assertEqual((u.on, u.mode, u.fan, u.room, u.target), (True, 'HEAT', 'MID', 27.5, 25))
        self.assertEqual(u.modes, ['HEAT', 'FAN', 'COOL', 'AUTO', 'AIR_DRY'])
        self.assertFalse(home.units[2].on)
        self.assertNotIn('/devices/fr-1/state', [c[1] for c in FakeThinQ.calls])   # not an air conditioner

    def test_find(self):
        self.write_token()
        home = self.home()
        self.assertEqual([u.id for u in home.find('suite')], ['ac-1'])        # no accent, no case
        self.assertEqual([u.id for u in home.find('SALA')], ['ac-2'])         # the exact name before a prefix
        self.assertEqual([u.id for u in home.find('sala  de jantar')], ['ac-3'])
        self.assertEqual([u.id for u in home.find('ac-3')], ['ac-3'])
        self.assertEqual([u.id for u in home.find('sala d')], ['ac-3'])       # a unique start
        self.assertEqual(len(home.find('all')), 3)
        self.assertEqual(home.find('quarto'), [])
        self.assertEqual([u.id for u in home.find('jantar')], ['ac-3'])   # the start of a word, if only one has it
        self.assertEqual(home.find('te'), [])                             # neither 'Suíte' nor anything starts so

    def test_the_target_follows_the_mode(self):
        self.write_token()
        u = self.home().units[0]
        u.set_target(22.5)   # in HEAT: heatTargetTemperature, not the read-only targetTemperature
        self.assertEqual(self.posts()[-1], {'temperatureInUnits': {'heatTargetTemperature': 22.5, 'unit': 'C'}})
        FakeThinQ.states['ac-1'] = state(mode='COOL', target=24)
        u.refresh()
        u.set_target(23.3)   # rounded to the unit's step
        self.assertEqual(self.posts()[-1], {'temperatureInUnits': {'coolTargetTemperature': 23.5, 'unit': 'C'}})
        with self.assertRaisesRegex(self.h.ThinQError, '18 to 30°C in cool'):
            u.set_target(16)
        FakeThinQ.states['ac-1'] = state(mode='FAN')
        u.refresh()
        self.assertIsNone(u.setting())
        with self.assertRaisesRegex(self.h.ThinQError, 'no temperature in fan'):
            u.set_target(22)

    def test_a_writable_target_temperature(self):
        prof = copy.deepcopy(PROFILE)   # an older unit: only "temperature", whose targetTemperature is writable
        del prof['property']['temperatureInUnits']
        t = prof['property']['temperature']
        for k in ('coolTargetTemperature', 'heatTargetTemperature', 'autoTargetTemperature'):
            del t[k]
        t['targetTemperature'] = rng(16, 30, 1)
        FakeThinQ.profile = prof
        self.write_token()
        u = self.home().units[0]
        u.set_target(21)
        self.assertEqual(self.posts()[-1], {'temperature': {'targetTemperature': 21, 'unit': 'C'}})

    def test_controls(self):
        self.write_token()
        u = self.home().units[1]
        u.set_power(False)
        u.set_mode('cool')
        u.set_fan('high')
        posts = [(c[1], c[2].get('x-conditional-control'), c[3]) for c in FakeThinQ.calls if c[0] == 'POST']
        self.assertEqual(posts, [
            ('/devices/ac-2/control', 'true', {'operation': {'airConOperationMode': 'POWER_OFF'}}),
            ('/devices/ac-2/control', 'true', {'airConJobMode': {'currentJobMode': 'COOL'}}),
            ('/devices/ac-2/control', 'true', {'airFlow': {'windStrength': 'HIGH'}}),
        ])
        with self.assertRaisesRegex(self.h.ThinQError, 'modes: heat fan cool auto air_dry'):
            u.set_mode('turbo')

    # ---- the command line ----

    def test_command_line(self):
        self.write_token()
        code, out, _ = self.run_cli('aircon')
        self.assertEqual(code, 0)
        self.assertEqual(out.splitlines(), ['Suíte: on, heat, 25°C, fan mid, room 27.5°C',
                                            'Sala: on, heat, 30°C, fan mid, room 28.5°C',
                                            'Sala de Jantar: off, room 27°C'])
        code, out, _ = self.run_cli('aircon', 'sala', 'de', 'jantar', 'temp', '21,5')
        self.assertEqual((code, out), (0, 'Sala de Jantar: ok\n'))
        self.assertEqual(self.posts()[-1], {'temperatureInUnits': {'heatTargetTemperature': 21.5, 'unit': 'C'}})
        code, out, _ = self.run_cli('aircon', 'all', 'off')
        self.assertEqual(code, 0)
        self.assertEqual(len([p for p in self.posts() if p == {'operation': {'airConOperationMode': 'POWER_OFF'}}]), 3)
        code, out, _ = self.run_cli('devices')
        self.assertIn('fr-1  refrigerator  Cozinha  GR-X', out)
        self.assertIn('ac-1  air_conditioner  Suíte  RAC_056905_WW', out)

    def test_command_line_which_one(self):
        self.write_token()
        with self.assertRaisesRegex(self.h.ThinQError, 'which one\\? Suíte, Sala, Sala de Jantar, or all'):
            self.run_cli('aircon', 'on')
        with open(self.h.CONF_FILES[0], 'w') as f:
            f.write('aircon sala\n')
        self.assertEqual(self.run_cli('aircon', 'on')[1], 'Sala: ok\n')   # home.conf names the default
        with self.assertRaisesRegex(self.h.ThinQError, 'no air conditioner named quarto'):
            self.run_cli('aircon', 'quarto', 'on')
        code, _, err = self.run_cli('aircon', 'suite', 'temp', '40')
        self.assertEqual((code, err), (1, 'Suíte: 16 to 30°C in heat\n'))
        self.assertEqual(self.run_cli('fridge')[0], self.h.USAGE)

    # ---- the widget ----

    def test_widget_without_token_asks_nothing(self):
        w = self.h.Widget(self.h.config())
        w.load()
        self.assertIn('No token', plain(w.lines()))
        self.assertEqual(FakeThinQ.calls, [])

    def test_widget_lists_and_selects(self):
        self.write_token()
        with open(self.h.CONF_FILES[0], 'w') as f:
            f.write('aircon sala\n')
        w = self.h.Widget(self.h.config())
        w.load()
        text = plain(w.lines())
        self.assertIn('Sala   ● on', text)                 # the first selected is the one home.conf names
        self.assertRegex(text, r'▸ Sala +● heat +30°')
        self.assertRegex(text, r'Sala de Jantar +○ off +room 27°')
        self.assertRegex(text, r'Cozinha +refrigerator')
        w.key('j')
        self.assertIn('Sala de Jantar   ○ off', plain(w.lines()))
        w.key('j')
        w.key(self.h.DOWN)   # it wraps round: Suíte, then Sala
        self.assertEqual(w.unit().id, 'ac-2')
        w.key('k')
        self.assertEqual(w.unit().id, 'ac-1')

    def test_widget_temperature_is_per_unit(self):
        self.write_token()
        w = self.h.Widget(self.h.config())
        w.load()
        for _ in range(3):
            w.key('+')
        w.key('-')
        self.assertEqual(w.pending[1], 26)   # 25 + 3 x 0.5 - 0.5: the unit's step
        self.assertFalse(self.posts())        # nothing sent while the keys go
        self.assertIn(self.h.big('26')[1], plain(w.lines()))   # the typed target in the large digits
        with mock.patch.object(w, 'act') as act:
            w.key('j')                       # moving to another unit sends what was typed for this one
        act.assert_called_once()
        u, what, degrees = act.call_args.args
        self.assertEqual((u.id, what, degrees), ('ac-1', 'set_target', 26))
        self.assertIsNone(w.pending)

    def test_widget_without_air_conditioners(self):
        saved = DEVICES[:]
        DEVICES[:] = [d for d in DEVICES if d['deviceId'].startswith('fr')]
        try:
            self.write_token()
            w = self.h.Widget(self.h.config())
            w.load()
            text = plain(w.lines())
            self.assertIn('nothing to control in this house', text)
            self.assertIn('Cozinha  refrigerator', text)
            w.key(' ')   # nothing to act on: no error
        finally:
            DEVICES[:] = saved


    # ---- scenes ----

    def write_conf(self, text, path=None):
        with open(path or self.h.CONF_FILES[0], 'w') as f:
            f.write(text)

    def test_scene_syntax(self):
        st = self.h.settings
        self.assertEqual(st(['heat', '23°C', 'fan', 'low']), {'mode': 'HEAT', 'temp': 23.0, 'fan': 'LOW', 'power': True})
        self.assertEqual(st(['cool', '19', 'fan', 'medium']), {'mode': 'COOL', 'temp': 19.0, 'fan': 'MID', 'power': True})
        self.assertEqual(st(['21,5c']), {'temp': 21.5, 'power': True})
        self.assertEqual(st(['fan']), {'mode': 'FAN', 'power': True})   # fan alone is the mode
        self.assertEqual(st(['off']), {'power': False})
        self.assertIsNone(st(['warm']))
        line = self.h.scene_line
        self.assertEqual(line(['all', 'heat', '23°C']), ('all', {'mode': 'HEAT', 'temp': 23.0, 'power': True}))
        self.assertEqual(line(['sala', 'de', 'jantar,', 'quarto', 'off']), (['sala de jantar', 'quarto'], {'power': False}))
        self.assertIsNone(line(['quarto']))

    def test_scenes_in_the_files(self):
        system, user = os.path.join(self.tmp.name, 'system.conf'), self.h.CONF_FILES[0]
        self.h.CONF_FILES = [system, user]
        self.write_conf('scene inverno aircon all heat 25°C\nscene sair aircon all off\n', system)
        self.write_conf('# mine\nscene inverno aircon all heat 23°C fan low   # cold days\n'
                        'scene Noite aircon quarto, suíte cool 22 fan low\nscene noite aircon sala off\n'
                        'scene broken aircon all warm\nscene alone\nscene luz light sala off\n'
                        'scene velho all off\n', user)
        c = self.h.config()
        self.assertEqual([sc['name'] for sc in c['scenes']], ['inverno', 'sair', 'Noite'])
        inverno = c['scenes'][0]['lines']
        self.assertEqual(inverno, [('aircon', 'all', {'mode': 'HEAT', 'temp': 23.0, 'fan': 'LOW', 'power': True},
                                    'aircon all heat 23°C fan low')])   # the user's replaces the system's
        self.assertEqual(len(c['scenes'][2]['lines']), 2)        # the lines of a name add up
        self.assertEqual(len(c['bad']), 4)                        # a bad line is ignored, and said
        self.assertTrue(c['bad'][0].endswith(':5: scene broken aircon all warm'))
        self.assertTrue(c['bad'][2].endswith(':7: scene luz light sala off'))   # a kind there is no device for
        self.assertTrue(c['bad'][3].endswith(':8: scene velho all off'))        # no kind: not read as aircon

    def test_scene_plan(self):
        self.write_token()
        home = self.home()
        on, off = home.units[0], home.units[2]   # Suíte on in heat at 25, fan mid; Sala de Jantar off
        self.assertEqual(on.plan({'power': True, 'mode': 'HEAT', 'temp': 23, 'fan': 'MID'}),
                         [{'temperatureInUnits': {'heatTargetTemperature': 23, 'unit': 'C'}}])   # what is so, left out
        self.assertEqual(off.plan({'power': True, 'mode': 'COOL', 'temp': 19, 'fan': 'MID'}), [
            {'operation': {'airConOperationMode': 'POWER_ON'}},
            {'airConJobMode': {'currentJobMode': 'COOL'}},
            {'temperatureInUnits': {'coolTargetTemperature': 19, 'unit': 'C'}}])   # the target of the new mode
        self.assertEqual(off.plan({'power': False}), [])
        self.assertEqual(on.plan({'power': False}), [{'operation': {'airConOperationMode': 'POWER_OFF'}}])
        with self.assertRaisesRegex(self.h.ThinQError, '18 to 30°C in cool'):
            on.plan({'power': True, 'mode': 'COOL', 'temp': 17})   # checked before anything is sent

    def test_scene_runs(self):
        self.write_token()
        self.write_conf('scene noite aircon all cool 22 fan low\nscene noite aircon sala off\nscene noite aircon quarto heat 20\n')
        scene = self.h.config()['scenes'][0]
        with mock.patch.object(self.h.time, 'sleep'):
            results = self.home().scene(scene)
        by = {(u.name if hasattr(u, 'name') else u): (steps, err) for u, steps, err in results}
        self.assertEqual(by['Sala'], ([{'operation': {'airConOperationMode': 'POWER_OFF'}}], None))   # a later line wins
        self.assertEqual(by['Sala de Jantar'][0][0], {'operation': {'airConOperationMode': 'POWER_ON'}})
        self.assertEqual(by['quarto'], ([], 'no such air conditioner'))
        sent = [(c[1], c[3]) for c in FakeThinQ.calls if c[0] == 'POST']
        self.assertIn(('/devices/ac-1/control', {'airConJobMode': {'currentJobMode': 'COOL'}}), sent)
        self.assertIn(('/devices/ac-1/control', {'temperatureInUnits': {'coolTargetTemperature': 22, 'unit': 'C'}}), sent)
        self.assertNotIn('/devices/fr-1/control', [c[0] for c in sent])
        suite = [b for path, b in sent if path == '/devices/ac-1/control']
        self.assertEqual(suite[0], {'airConJobMode': {'currentJobMode': 'COOL'}})   # already on: the mode first

    def test_scene_command_line(self):
        self.write_conf('scene inverno aircon all heat 23°C fan low\nscene verao aircon all cool 19°C fan mid\n')
        code, out, _ = self.run_cli('scene')   # the list needs no token and no call
        self.assertEqual((code, out), (0, 'inverno\n  aircon all heat 23°C fan low\nverao\n  aircon all cool 19°C fan mid\n'))
        self.assertEqual(FakeThinQ.calls, [])
        self.write_token()
        code, out, _ = self.run_cli('scene', 'verão', '--dry-run')   # accents aside
        self.assertEqual(code, 0)
        self.assertIn('Sala de Jantar: {"operation": {"airConOperationMode": "POWER_ON"}}', out)
        self.assertFalse(self.posts())                                  # a dry run sends nothing
        with mock.patch.object(self.h.time, 'sleep'):
            code, out, _ = self.run_cli('scene', 'inverno')
        self.assertEqual(code, 0)
        self.assertIn('Suíte: ok', out)
        with self.assertRaisesRegex(self.h.ThinQError, 'no scene praia: inverno, verao'):
            self.run_cli('scene', 'praia')

    def test_scene_failures_exit_1(self):
        self.write_token()
        self.write_conf('scene gelo aircon all cool 10\n')   # below every unit's range
        code, _, err = self.run_cli('scene', 'gelo')
        self.assertEqual(code, 1)
        self.assertIn('Suíte: 18 to 30°C in cool', err)
        self.assertFalse(self.posts())

    def test_widget_scenes(self):
        self.write_token()
        self.write_conf('scene inverno aircon all heat 23°C fan low\nscene verao aircon all cool 19°C fan mid\n')
        w = self.h.Widget(self.h.config())
        w.load()
        self.assertIn('scenes  1 inverno  2 verao', plain(w.lines()))
        with mock.patch.object(w, 'run_scene') as run:
            w.key('2')
            w.key('3')   # no third scene: nothing
        run.assert_called_once()
        self.assertEqual(run.call_args.args[0]['name'], 'verao')


    # ---- the house at a glance ----

    def test_status(self):
        self.write_token()
        code, out, _ = self.run_cli('status')
        self.assertEqual(code, 0)
        lines = out.splitlines()
        self.assertEqual(lines[0], 'aircon')
        self.assertEqual(lines[4], 'refrigerator')                    # a group per kind, in the order LG lists them
        self.assertRegex(lines[1], r'^  Suíte +on +heat +25° +fan mid +room 27.5°$')
        self.assertRegex(lines[3], r'^  Sala de Jantar +off +room 27°$')
        self.assertEqual(lines[1].index('room'), lines[3].index('room'))   # on and off rows line up
        self.assertEqual(lines[5].split(), ['Cozinha', 'GR-X'])
        self.assertNotIn('\033', out)                                  # no colour into a pipe

    def test_status_with_a_unit_offline(self):
        self.write_token()
        real = self.h.ThinQ.state

        def state(api, device):
            if device == 'ac-2':
                raise self.h.ThinQError('the unit is offline')
            return real(api, device)
        with mock.patch.object(self.h.ThinQ, 'state', state):
            code, out, _ = self.run_cli('status')
        self.assertEqual(code, 1)                                       # a script can tell
        self.assertRegex(out, r'  Sala +the unit is offline')
        self.assertRegex(out, r'  Suíte +on')

    def test_list_is_devices(self):
        self.write_token()
        self.assertEqual(self.run_cli('list')[1], self.run_cli('devices')[1])

    # ---- what it is waiting for ----

    def test_spinner_on_a_terminal(self):
        self.write_token()
        slow = self.h.ThinQ.call

        def call(api, *a, **k):   # slow enough for the spinner to draw
            self.h.time.sleep(0.25)
            return slow(api, *a, **k)
        with mock.patch.object(self.h.ThinQ, 'call', call):
            code, out, err = self.run_cli('aircon', tty=True)
        self.assertEqual(code, 0)
        self.assertIn('Suíte: on, heat', out)               # the results on standard output, untouched
        self.assertIn('LG ThinQ: the devices of the account', err)
        self.assertRegex(err, r'reading: \d/3')             # the progress, unit by unit
        self.assertIn('⠋', err)
        self.assertTrue(err.endswith('\r\033[K\033[?25h'))  # wiped at the end, the cursor back

    def test_no_spinner_in_a_pipe_or_quiet(self):
        self.write_token()
        self.assertEqual(self.run_cli('aircon')[2], '')
        self.assertEqual(self.run_cli('aircon', tty=True, quiet=True)[2], '')

    def test_spinner_of_a_scene(self):
        self.write_token()
        self.write_conf('scene inverno aircon all heat 23°C fan low\n')
        with mock.patch.object(self.h.time, 'sleep'):
            done = []
            spin = self.h.Spinner(quiet=True)
            count = self.h.counter(spin, 'inverno', 3)
            self.home().scene(self.h.config()['scenes'][0], done=lambda u: (done.append(u.name), count(u)))
        self.assertEqual(sorted(done), ['Sala', 'Sala de Jantar', 'Suíte'])
        self.assertRegex(spin.text, r'^inverno: 3/3 · ')

    def test_widget_turns_while_busy(self):
        self.write_token()
        w = self.h.Widget(self.h.config())
        w.load()
        self.assertNotIn('⠋', plain(w.lines()))
        w.busy, w.note = True, 'Sala...'
        self.assertIn('⠋ Sala...', plain(w.lines()))
        w.frame += 1
        self.assertIn('⠙ Sala...', plain(w.lines()))   # it turns
        w.note = ''
        self.assertIn('reading...', plain(w.lines()))



# ---- Samsung: a fake SmartThings with the user's TV (a UN50KU6000 of 2016, 27/10/2026) ----

def st_tv_status(on=True, volume=3, inp='HDMI1', sound='Música', muted=False):
    v = lambda x: {'value': x}
    return {'components': {'main': {
        'switch': {'switch': v('on' if on else 'off')},
        'audioVolume': {'volume': v(volume)},
        'audioMute': {'mute': v('muted' if muted else 'unmuted')},
        'mediaInputSource': {'supportedInputSources': v([]), 'inputSource': v('digitalTv')},
        'samsungvd.mediaInputSource': {'supportedInputSourcesMap': v([{'id': 'dtv', 'name': 'TV'},
                                                                      {'id': 'HDMI1', 'name': 'Desconhecido (HDMI 1/DVI)'}]),
                                       'inputSource': v(inp)},
        'custom.soundmode': {'supportedSoundModes': v(['Padrão', 'Música', 'Filme', 'Voz Destacada', 'Amplificar']),
                             'soundMode': v(sound)},
        'samsungvd.supportsPowerOnByOcf': {'supportsPowerOnByOcf': v('false')}}}}


ST_DEVICES = [
    {'deviceId': 'tag-1', 'label': 'SmartTag', 'type': 'BLE_D2D', 'components': [{'id': 'main', 'categories': [{'name': 'Tag'}]}]},
    {'deviceId': 'tv-1', 'label': '[TV] Bichones Living Room', 'type': 'OCF',
     'ocf': {'modelNumber': 'UN50KU6000', 'ocfDeviceType': 'oic.d.tv'},
     'components': [{'id': 'main', 'categories': [{'name': 'Television'}]}]},
]


class FakeST(http.server.BaseHTTPRequestHandler):
    """Answers as api.smartthings.com/v1 does; the device list in two pages, to follow _links.next. OAuth as
    developer.smartthings.com says: Basic client auth, a refresh token good once, a new pair each time."""
    calls, status, health, fail = [], None, 'ONLINE', None
    access, refresh, grants = {'st-secret'}, {}, []   # valid bearers; refresh token -> its client; token calls
    oauth = None                                      # the app's OAuth settings once it is made

    def reply(self, code, body):
        data = json.dumps(body).encode()
        self.send_response(code)
        self.send_header('Content-Type', 'application/json')
        self.send_header('Content-Length', str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def handle_one(self, method):
        n = int(self.headers.get('Content-Length') or 0)
        raw = self.rfile.read(n) if n else b''
        if self.path == '/v1/oauth/token':
            return self.token(urllib.parse.parse_qs(raw.decode()))
        body = json.loads(raw) if raw else None
        FakeST.calls.append((method, self.path, self.headers, body))
        if FakeST.fail:
            return self.reply(FakeST.fail, {'error': {'code': 'X', 'message': 'nope'}})
        if self.headers.get('Authorization', '').removeprefix('Bearer ') not in FakeST.access:
            return self.reply(401, {'error': {'code': 'Unauthorized', 'message': 'expired'}})
        if self.path == '/v1/apps' and method == 'POST':
            FakeST.oauth = dict(body['oauth'])
            return self.reply(200, {'app': {'appId': 'app-1', 'appType': body['appType']},
                                    'oauthClientId': 'cid', 'oauthClientSecret': 'csecret'})
        if self.path == '/v1/apps/app-1/oauth':
            if method == 'PUT':
                FakeST.oauth = dict(body)
            return self.reply(200, FakeST.oauth)
        base = f'http://127.0.0.1:{self.server.server_address[1]}/v1/'
        if self.path == '/v1/devices':
            return self.reply(200, {'items': ST_DEVICES[:1], '_links': {'next': {'href': base + 'devices?page=2'}}})
        if self.path == '/v1/devices?page=2':
            return self.reply(200, {'items': ST_DEVICES[1:], '_links': {}})
        if self.path == '/v1/devices/tv-1/status':
            return self.reply(200, FakeST.status)
        if self.path == '/v1/devices/tv-1/health':
            return self.reply(200, {'state': FakeST.health})
        if self.path == '/v1/devices/tv-1/commands':
            return self.reply(200, {'results': [{'status': 'ACCEPTED'}]})
        self.reply(404, {'error': {'code': 'NotFound', 'message': 'no such path'}})

    def token(self, form):
        f = {k: v[0] for k, v in form.items()}
        FakeST.grants.append(f)
        if self.headers.get('Authorization') != 'Basic ' + base64.b64encode(b'cid:csecret').decode():
            return self.reply(401, {'error': 'invalid_client'})
        if f.get('grant_type') == 'authorization_code' and f.get('code') == 'the-code' \
                and f.get('redirect_uri') in (FakeST.oauth or {}).get('redirectUris', []):
            pass
        elif f.get('grant_type') == 'refresh_token' and FakeST.refresh.pop(f.get('refresh_token'), None):
            pass                                                  # good once: popped
        else:
            return self.reply(400, {'error': 'invalid_grant'})
        n = len(FakeST.grants)
        access, refresh = f'access-{n}', f'refresh-{n}'
        FakeST.access.add(access)
        FakeST.refresh[refresh] = 'cid'
        self.reply(200, {'access_token': access, 'refresh_token': refresh, 'token_type': 'bearer',
                         'expires_in': 86399, 'installed_app_id': 'inst-1'})

    def do_GET(self):
        self.handle_one('GET')

    def do_POST(self):
        self.handle_one('POST')

    def do_PUT(self):
        self.handle_one('PUT')

    def log_message(self, *a):
        pass


class SamsungTest(HomeTest):
    """The same house (LG's fake too), with Samsung's TV."""

    @classmethod
    def setUpClass(cls):
        super().setUpClass()
        cls.st_srv = http.server.ThreadingHTTPServer(('127.0.0.1', 0), FakeST)
        threading.Thread(target=cls.st_srv.serve_forever, daemon=True).start()

    @classmethod
    def tearDownClass(cls):
        cls.st_srv.shutdown()
        cls.st_srv.server_close()
        super().tearDownClass()

    def setUp(self):
        super().setUp()
        FakeST.calls, FakeST.status, FakeST.health, FakeST.fail = [], st_tv_status(), 'ONLINE', None
        FakeST.access, FakeST.refresh, FakeST.grants, FakeST.oauth = {'st-secret'}, {}, [], None
        self.h.SmartThings.BASE = f'http://127.0.0.1:{self.st_srv.server_address[1]}/v1/'
        with socket.socket() as probe:   # a free port for the sign-in's callback
            probe.bind(('127.0.0.1', 0))
            self.h.ST_REDIRECT = FakeST.redirect = f'http://localhost:{probe.getsockname()[1]}/callback'

    def write_st_token(self, mode=0o600):
        with open(self.h.ST_TOKEN_FILE, 'w') as f:
            f.write('st-secret\n')
        os.chmod(self.h.ST_TOKEN_FILE, mode)

    def st_home(self, lg=False):
        home = self.h.Home(self.h.ThinQ(self.h.token(), 'BR') if lg else None, self.h.SmartThings(self.h.secret(self.h.ST_TOKEN_FILE)))
        home.refresh()
        return home

    def commands(self):
        return [c[3]['commands'] for c in FakeST.calls if c[0] == 'POST']

    # The tests of HomeTest run here too: the LG side does not change with Samsung's token there.

    def test_tv_reads(self):
        self.write_st_token()
        home = self.st_home()
        self.assertEqual(FakeST.calls[0][2]['Authorization'], 'Bearer st-secret')
        self.assertEqual([d.name for d in home.devices], ['SmartTag', 'Bichones Living Room'])   # both pages; "[TV]" off
        tv = home.tvs[0]
        self.assertEqual((tv.on, tv.volume, tv.muted, tv.input, tv.input_name, tv.sound, tv.wakes),
                         (True, 3, False, 'HDMI1', 'HDMI1', 'Música', False))
        self.assertEqual(tv.inputs, [('dtv', 'TV'), ('HDMI1', 'HDMI1')])   # "Desconhecido (HDMI 1/DVI)" is HDMI1
        self.assertEqual(tv.line(), 'Bichones Living Room: on, HDMI1, volume 3, sound Música')
        self.assertEqual(home.devices[0].kind, 'tag')

    def test_tv_commands(self):
        self.write_st_token()
        tv = self.st_home().tvs[0]
        tv.set_volume(12)
        tv.set_volume('up')
        tv.set_mute(True)
        tv.set_input('tv')
        tv.set_sound('filme')
        tv.send_key('home')
        tv.set_power(False)
        c = lambda cap, cmd, *a: [{'component': 'main', 'capability': cap, 'command': cmd, 'arguments': list(a)}]
        self.assertEqual(self.commands(), [
            c('audioVolume', 'setVolume', 12), c('audioVolume', 'volumeUp'), c('audioMute', 'mute'),
            c('samsungvd.mediaInputSource', 'setInputSource', 'dtv'), c('custom.soundmode', 'setSoundMode', 'Filme'),
            c('samsungvd.remoteControl', 'send', 'HOME'), c('switch', 'off')])
        with self.assertRaisesRegex(self.h.HomeError, 'not turned on over the network'):
            tv.set_power(True)   # supportsPowerOnByOcf is false: nothing sent
        with self.assertRaisesRegex(self.h.HomeError, 'inputs: TV, HDMI1'):
            tv.set_input('hdmi 3')
        with self.assertRaisesRegex(self.h.HomeError, 'sound modes: Padrão, Música'):
            tv.set_sound('rock')
        self.assertEqual(len(self.commands()), 7)

    def test_tv_errors(self):
        self.write_st_token()
        FakeST.fail = 401
        with self.assertRaisesRegex(self.h.HomeError, 'SmartThings token is not valid or has expired'):
            self.st_home()
        FakeST.fail, FakeST.health = None, 'OFFLINE'
        tv = self.st_home().tvs[0]
        self.assertEqual((tv.error, tv.on), ('offline', False))

    def test_tv_token_refused_if_readable(self):
        self.write_st_token(0o644)
        with self.assertRaisesRegex(self.h.HomeError, 'chmod 600'):
            self.h.secret(self.h.ST_TOKEN_FILE)

    def test_one_maker_failing_leaves_the_other(self):
        self.write_token()
        self.write_st_token()
        FakeST.fail = 401
        home = self.st_home(lg=True)
        self.assertEqual(len(home.units), 3)
        self.assertEqual(home.tvs, [])
        self.assertEqual(home.errors[0][0], 'Samsung')

    def test_tv_scenes(self):
        self.write_token()
        self.write_st_token()
        self.write_conf('scene filme tv living volume 12 sound filme input hdmi1\nscene filme aircon sala cool 22\n'
                        'scene sair tv all off\nscene sair aircon all off\nscene liga tv all on\nscene tvx tv all loud\n')
        c = self.h.config()
        self.assertEqual([sc['name'] for sc in c['scenes']], ['filme', 'sair', 'liga'])
        self.assertTrue(c['bad'][0].endswith(':6: scene tvx tv all loud'))
        filme, sair, liga = c['scenes']
        home = self.st_home(lg=True)
        with mock.patch.object(self.h.time, 'sleep'):
            results = {(u.name if hasattr(u, 'name') else u): (steps, err) for u, steps, err in home.scene(filme)}
        self.assertEqual(results['Bichones Living Room'][0], [   # HDMI1 is already the input: not sent again
            {'component': 'main', 'capability': 'audioVolume', 'command': 'setVolume', 'arguments': [12]},
            {'component': 'main', 'capability': 'custom.soundmode', 'command': 'setSoundMode', 'arguments': ['Filme']}])
        self.assertIn('Sala', results)                           # one scene, two makers
        self.assertEqual([c['command'] for c in self.commands()[-1]], ['setVolume', 'setSoundMode'])   # one request
        res = {u.name: (steps, err) for u, steps, err in home.scene(sair, dry=True) if hasattr(u, 'name')}
        self.assertEqual(res['Bichones Living Room'][0][0]['command'], 'off')
        FakeST.status = st_tv_status(on=False)   # off: on is what it cannot do over the network
        res = {u.name: err for u, _, err in home.scene(liga, dry=True)}
        self.assertIn('not turned on over the network', res['Bichones Living Room'])
        self.assertEqual(len(home.members(filme)[0]), 2)

    def test_tv_command_line(self):
        self.write_st_token()
        code, out, _ = self.run_cli('tv')
        self.assertEqual((code, out), (0, 'Bichones Living Room: on, HDMI1, volume 3, sound Música\n'))
        self.assertEqual(self.run_cli('tv', 'volume', '15')[:2], (0, 'Bichones Living Room: ok\n'))   # the only TV: no name
        self.assertEqual(self.commands()[-1][0]['arguments'], [15])
        self.assertEqual(self.run_cli('tv', 'living', 'input', 'tv')[0], 0)
        code, _, err = self.run_cli('tv', 'on')
        self.assertEqual(code, 1)
        self.assertIn('its remote turns it on', err)
        self.assertEqual(self.run_cli('tv', 'volume', 'loud')[0], self.h.USAGE)
        with self.assertRaisesRegex(self.h.HomeError, 'no TV named quarto'):
            self.run_cli('tv', 'quarto', 'off')
        self.assertFalse([c for c in FakeThinQ.calls])   # tv asks nothing of LG

    def test_status_and_list_of_the_house(self):
        self.write_token()
        self.write_st_token()
        code, out, _ = self.run_cli('status')
        self.assertEqual(code, 0)
        self.assertRegex(out, r'tv\n  Bichones Living Room +on   HDMI1 +volume 3  sound Música')
        self.assertIn('aircon', out)
        code, out, _ = self.run_cli('list')
        self.assertIn('tv-1  tv  Bichones Living Room  UN50KU6000', out)
        self.assertIn('ac-1  air_conditioner  Suíte  RAC_056905_WW', out)
        os.remove(self.h.TOKEN_FILE)
        code, out, _ = self.run_cli('status')   # Samsung alone
        self.assertEqual(code, 0)
        self.assertNotIn('aircon', out)
        with self.assertRaisesRegex(self.h.HomeError, 'no LG token'):
            self.run_cli('aircon')

    def test_widget_controls_the_tv(self):
        self.write_token()
        self.write_st_token()
        w = self.h.Widget(self.h.config())
        w.load()
        self.assertEqual([x.name for x in w.home.controls][-1], 'Bichones Living Room')
        text = plain(w.lines())
        self.assertRegex(text, r'Bichones Living Room +● HDMI1 +vol 3')
        w.sel = len(w.home.controls) - 1
        text = plain(w.lines())
        self.assertIn('Bichones Living Room   ● on', text)
        self.assertIn(self.h.big('3')[1], text)                  # the volume in the large digits
        self.assertIn('+- volume  m mute  i input  s sound', text)
        with mock.patch.object(w, 'act') as act:
            for k in ('+', '-', 'm', 'i', 's', ' '):
                w.key(k)
        self.assertEqual([c.args[1:] for c in act.call_args_list], [
            ('set_volume', 'up'), ('set_volume', 'down'), ('set_mute', True), ('set_input', 'dtv'),
            ('set_sound', 'Filme'), ('set_power', False)])

    def test_no_token_at_all(self):
        code = self.run_cli('status')[0]
        self.assertIn('no token', code)


    # ---- signing in to SmartThings (OAuth), and the session renewing itself ----

    def sign_in(self, answer=None):
        """carbonian-home login samsung, with a browser that allows at once and goes back to the callback."""
        seen = {}

        def browser(url):
            q = {k: v[0] for k, v in urllib.parse.parse_qs(urllib.parse.urlsplit(url).query).items()}
            seen.update(q, url=url)
            back = answer(q) if answer else {'code': 'the-code', 'state': q['state']}
            threading.Thread(target=lambda: urllib.request.urlopen(
                self.h.ST_REDIRECT + '?' + urllib.parse.urlencode(back), timeout=5).read()).start()
        said = []
        self.h.st_login(out=said.append, wait=5, browser=browser)
        return seen, said

    def test_login_registers_and_signs_in(self):
        self.write_st_token()
        seen, said = self.sign_in()
        app = [c for c in FakeST.calls if c[1] == '/v1/apps'][0][3]
        self.assertEqual((app['appType'], app['classifications'], app['singleInstance'], app['principalType']),
                         ('API_ONLY', ['CONNECTED_SERVICE'], True, 'LOCATION'))
        self.assertEqual(app['oauth']['redirectUris'], [self.h.ST_REDIRECT])
        self.assertEqual(app['oauth']['scope'], ['r:devices:*', 'x:devices:*', 'r:locations:*'])
        self.assertTrue(seen['url'].startswith(self.h.SmartThings.BASE + 'oauth/authorize?'))
        self.assertEqual((seen['client_id'], seen['response_type'], seen['redirect_uri']), ('cid', 'code', self.h.ST_REDIRECT))
        for f in (self.h.ST_APP_FILE, self.h.ST_SESSION_FILE):
            self.assertEqual(os.stat(f).st_mode & 0o777, 0o600)
        session = self.h.read_json_secret(self.h.ST_SESSION_FILE)
        self.assertEqual((session['access_token'], session['refresh_token']), ('access-1', 'refresh-1'))
        self.assertIn('rm ' + self.h.ST_TOKEN_FILE, said[-1])   # the PAT is not needed now
        os.remove(self.h.ST_TOKEN_FILE)
        tv = self.st_home_signed_in().tvs[0]                     # and Samsung is asked through the session
        self.assertEqual(tv.volume, 3)
        self.assertEqual([c for c in FakeST.calls if c[1] == '/v1/devices'][-1][2]['Authorization'], 'Bearer access-1')
        seen, _ = self.sign_in()                                 # signing in again reuses the app
        self.assertEqual(len([c for c in FakeST.calls if c[1] == '/v1/apps']), 1)

    def st_home_signed_in(self):
        home = self.h.Home(None, self.h.smartthings())
        home.refresh()
        return home

    def test_login_refuses_a_foreign_answer(self):
        self.write_st_token()
        with self.assertRaisesRegex(self.h.HomeError, 'not this sign-in'):
            self.sign_in(lambda q: {'code': 'the-code', 'state': 'someone-else'})
        self.assertFalse(os.path.exists(self.h.ST_SESSION_FILE))
        with self.assertRaisesRegex(self.h.HomeError, 'access_denied'):
            self.sign_in(lambda q: {'error': 'access_denied', 'state': q['state']})
        self.assertFalse(os.path.exists(self.h.ST_SESSION_FILE))

    def test_login_needs_a_pat_once(self):
        with self.assertRaisesRegex(self.h.HomeError, 'Apps, Devices, Locations'):
            self.h.st_login(out=lambda *a: None, wait=1, browser=lambda u: None)

    def test_session_renews_itself(self):
        self.write_st_token()
        self.sign_in()
        os.remove(self.h.ST_TOKEN_FILE)
        data = self.h.read_json_secret(self.h.ST_SESSION_FILE)
        data['expires_at'] = 0                               # it has run out: renewed before the call
        self.h.write_json_secret(self.h.ST_SESSION_FILE, data)
        self.st_home_signed_in()
        self.assertEqual(FakeST.grants[-1]['grant_type'], 'refresh_token')
        self.assertEqual(self.h.read_json_secret(self.h.ST_SESSION_FILE)['access_token'], 'access-2')
        FakeST.access.discard('access-2')                    # refused before its time: renewed once, asked again
        self.st_home_signed_in()
        self.assertEqual(self.h.read_json_secret(self.h.ST_SESSION_FILE)['access_token'], 'access-3')
        FakeST.refresh.clear()                               # the refresh token is gone too: say what to do
        FakeST.access.clear()
        with self.assertRaisesRegex(self.h.HomeError, 'login samsung'):
            self.st_home_signed_in()

    def test_login_with_an_https_callback(self):
        """SmartThings refuses localhost for some apps (403): an https callback, its address pasted back."""
        self.write_st_token()
        self.sign_in()                                    # the app made with localhost, as on the user's account
        cb = 'https://carbonian.org/home/callback'
        self.write_conf(f'samsung-callback {cb}\n')
        said, seen = [], {}

        def paste_in(stdin, form):
            """What the person pastes in the terminal (a real pipe): the address, the page's line, the code alone."""
            def browser(url):
                seen.update({k: v[0] for k, v in urllib.parse.parse_qs(urllib.parse.urlsplit(url).query).items()})
                line = {'address': f"{cb}?code=the-code&state={seen['state']}", 'page': f"the-code:{seen['state']}",
                        'code': 'the-code'}[form]
                os.write(stdin, f"  {line}  \n".encode())
            return browser

        def login_pasting(form='address'):
            r, w = os.pipe()
            with os.fdopen(r) as stdin, mock.patch.object(self.h.sys, 'stdin', stdin):
                self.h.st_login(out=said.append, wait=5, browser=paste_in(w, form))
            os.close(w)
        login_pasting()
        self.assertEqual(seen['redirect_uri'], cb)
        self.assertEqual(FakeST.oauth['redirectUris'], [self.h.ST_REDIRECT, cb])   # added, the old one kept
        self.assertIn('now has the callback ' + cb, said[0])
        self.assertEqual(FakeST.grants[-1]['redirect_uri'], cb)
        self.assertEqual(self.h.read_json_secret(self.h.ST_SESSION_FILE)['access_token'], 'access-2')
        puts = len([c for c in FakeST.calls if c[0] == 'PUT'])
        login_pasting()                                   # signed in again: the callback is there already
        self.assertEqual(len([c for c in FakeST.calls if c[0] == 'PUT']), puts)
        self.assertIn('copy the code the page shows', ' '.join(said))
        login_pasting('page')                             # CODE:STATE, as the callback page shows it
        self.assertEqual(self.h.read_json_secret(self.h.ST_SESSION_FILE)['access_token'], 'access-4')
        login_pasting('code')                             # the code alone: taken, the unchecked state said
        self.assertTrue(any('could not be checked' in x for x in said[-3:]))
        self.assertEqual(self.h.read_json_secret(self.h.ST_SESSION_FILE)['access_token'], 'access-5')
        r, w = os.pipe()                                  # a CODE:STATE of another sign-in: refused
        with os.fdopen(r) as stdin, mock.patch.object(self.h.sys, 'stdin', stdin), \
                self.assertRaisesRegex(self.h.HomeError, 'not this sign-in'):
            self.h.st_login(out=said.append, wait=5, browser=lambda url: os.write(w, b'the-code:someone-else\n'))
        os.close(w)

    def test_callback_page(self):
        """website's home/callback/index.html: it shows CODE:STATE to copy, and goes nowhere with it."""
        site = next((d / 'website' for d in REPO.parents if (d / 'website' / '.git').exists()), REPO / 'missing')
        roots = [r for r in (site / 'home' / 'callback', site / '.claude' / 'worktrees' / 'home-callback' / 'home' / 'callback')
                 if (r / 'index.html').exists()]
        if not roots:
            self.skipTest('the website repository (or its home-callback branch) is not beside this one')
        page = roots[-1] / 'index.html'
        text = re.sub(r'<!--.*?-->', '', page.read_text(), flags=re.S)   # what runs, not what explains it
        self.assertIn('code + ":" + state', text)                       # the line carbonian-home reads
        self.assertIn('no-referrer', text)
        for gone in ('localhost', 'location.replace', 'location.href =', 'innerHTML', 'fetch(', '<script src', '<link'):
            self.assertNotIn(gone, text)                                  # no redirect, nothing loaded or sent
        self.assertNotRegex(text, r'https?://')                           # no host at all
        self.assertEqual(re.findall(r'src="([^"]+)"', text), ['/carbonian-crystal.svg'])   # the site's own crystal only
        self.assertIn('samsung: { name: "Samsung SmartThings"', text)    # the maker the sign-in names
        self.assertEqual((roots[-1] / 'samsung' / 'index.html').read_text(), page.read_text())   # its copy, the same

    def test_login_refuses_a_plain_http_callback(self):
        self.write_st_token()
        with self.assertRaisesRegex(self.h.HomeError, 'must be https'):
            self.h.st_login(out=lambda *a: None, wait=1, browser=lambda u: None, redirect='http://example.com/cb')

    def test_two_processes_renewing_at_once(self):
        self.write_st_token()
        self.sign_in()
        data = self.h.read_json_secret(self.h.ST_SESSION_FILE)
        data['expires_at'] = 0
        self.h.write_json_secret(self.h.ST_SESSION_FILE, data)
        widget, command = self.h.STSession(), self.h.STSession()   # both read the old session
        self.assertEqual(widget.bearer(), 'access-2')
        self.assertEqual(command.bearer(), 'access-2')             # it reads the file again: no second refresh
        self.assertEqual([g['grant_type'] for g in FakeST.grants], ['authorization_code', 'refresh_token'])



class CancelTest(unittest.TestCase):
    """carbonian-home login samsung as its own process, cancelled while it waits: Ctrl+C, SIGTERM, SIGHUP, or nothing
    pasted. It must say so, leave with the shell's code, close its server and keep no session."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.env = dict(os.environ, XDG_CONFIG_HOME=os.path.join(self.tmp.name, 'config'),
                        XDG_STATE_HOME=os.path.join(self.tmp.name, 'state'), BROWSER='true')
        conf = os.path.join(self.env['XDG_CONFIG_HOME'], 'carbonian')
        os.makedirs(conf)
        app = os.path.join(conf, 'smartthings-app')   # registered already, no PAT: nothing asked of SmartThings first
        with open(app, 'w') as f:
            json.dump({'app_id': 'app-1', 'client_id': 'cid', 'client_secret': 'csecret'}, f)
        os.chmod(app, 0o600)
        with socket.socket() as probe:
            probe.bind(('127.0.0.1', 0))
            self.port = probe.getsockname()[1]
        self.conf = os.path.join(conf, 'home.conf')
        self.session = os.path.join(self.env['XDG_STATE_HOME'], 'carbonian', 'smartthings-session')

    def tearDown(self):
        self.tmp.cleanup()

    def login(self, callback, sig=None, ctrl_d=False):
        with open(self.conf, 'w') as f:
            f.write(f'samsung-callback {callback}\n')
        master, slave = os.openpty()                   # its input is a terminal, as when a person runs it
        proc = subprocess.Popen([sys.executable, '-u', str(PROGRAM), 'login', 'samsung'], env=self.env,
                                stdin=slave, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        os.close(slave)
        self.addCleanup(os.close, master)
        out = ''
        while 'cancels' not in out:            # it waits for the browser now
            line = proc.stdout.readline()
            if not line:                       # its stderr only now: read before, it waits for the end
                self.fail('the sign-in ended before it waited: ' + proc.stderr.read())
            out += line
        if sig:
            proc.send_signal(sig)
        if ctrl_d:
            os.write(master, b'\x04')         # Ctrl+D at the start of a line: the end of the input
        _, err = proc.communicate(timeout=10)
        return proc.returncode, err

    def assert_cancelled(self, code, err, expect):
        self.assertEqual(code, expect)
        self.assertIn('the sign-in is cancelled; nothing of it is kept', err)
        self.assertNotIn('Traceback', err)
        self.assertFalse(os.path.exists(self.session))

    def test_signals_while_the_server_waits(self):
        for sig in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
            code, err = self.login(f'http://localhost:{self.port}/callback', sig=sig)
            self.assert_cancelled(code, err, 128 + sig)
            with socket.socket() as again:     # the server is closed: its port is free
                again.bind(('127.0.0.1', self.port))

    def test_cancel_while_waiting_for_the_paste(self):
        code, err = self.login('https://carbonian.org/home/callback', sig=signal.SIGTERM)
        self.assert_cancelled(code, err, 128 + signal.SIGTERM)
        code, err = self.login('https://carbonian.org/home/callback', ctrl_d=True)   # Ctrl+D on a terminal
        self.assert_cancelled(code, err, 128 + signal.SIGINT)

    def test_a_secret_written_whole_or_not_at_all(self):
        loader = importlib.machinery.SourceFileLoader('carbonian_home_w', str(PROGRAM))
        spec = importlib.util.spec_from_loader('carbonian_home_w', loader)
        h = importlib.util.module_from_spec(spec)
        loader.exec_module(h)
        path = os.path.join(self.tmp.name, 'secret')
        h.write_json_secret(path, {'v': 1})
        with mock.patch.object(h.json, 'dump', side_effect=KeyboardInterrupt):
            with self.assertRaises(KeyboardInterrupt):
                h.write_json_secret(path, {'v': 2})
        self.assertFalse([f for f in os.listdir(self.tmp.name) if f.endswith('.tmp')])   # no half file left
        self.assertEqual(h.read_json_secret(path), {'v': 1})                              # the old one whole


if __name__ == '__main__':
    unittest.main()
