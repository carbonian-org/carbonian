"""carbonian-home against a fake ThinQ Connect server (no LG account, no network, no compositor).
The profile and the state have the shapes a real unit gives (an LG RAC_056905_WW, 27/10/2026): targetTemperature
is read-only there, and each mode writes its own target."""
import copy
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
            self.assertIn('no air conditioner in this account', text)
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


if __name__ == '__main__':
    unittest.main()
