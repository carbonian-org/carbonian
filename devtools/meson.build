project('carbonian-devtools', 'c',
  version: '0.1.0',
  license: 'MIT',
  default_options: ['c_std=gnu11', 'warning_level=2', 'buildtype=release'])

add_project_arguments('-Wno-unused-parameter', language: 'c')
wl_client = dependency('wayland-client')
scanner = find_program(
  dependency('wayland-scanner', native: true).get_variable('wayland_scanner'), native: true)

xml = 'protocols/wlr-screencopy-unstable-v1.xml'
sc_h = custom_target('screencopy-h', input: xml,
  output: 'wlr-screencopy-unstable-v1-client-protocol.h',
  command: [scanner, 'client-header', '@INPUT@', '@OUTPUT@'])
sc_c = custom_target('screencopy-c', input: xml,
  output: 'wlr-screencopy-unstable-v1-protocol.c',
  command: [scanner, 'private-code', '@INPUT@', '@OUTPUT@'])

executable('carbonian-cast', ['src/carbonian-cast.c', sc_h, sc_c],
  dependencies: wl_client, install: true)

install_data('data/init-cast', install_dir: get_option('prefix') / 'lib/carbonian', install_mode: 'rwxr-xr-x')
install_data('data/carbonian-cast.service', install_dir: get_option('prefix') / 'lib/systemd/system')
install_data('data/README', install_dir: get_option('datadir') / 'doc/carbonian-devtools')

# the dev loop's helpers (test machines only): the virtual keyboard that types a login, and what drives it
executable('carbonian-type', 'autotype/carbonian-type.c', install: true, install_dir: get_option('prefix') / 'lib/carbonian')
executable('carbonian-hold', 'autotype/hold.c', install: true, install_dir: get_option('prefix') / 'lib/carbonian')
install_data('autotype/autologin-test-run', install_dir: get_option('prefix') / 'lib/carbonian', install_mode: 'rwxr-xr-x')
install_data('autotype/carbonian-autologin-test', 'data/carbonian-dev-restart', install_dir: get_option('bindir'), install_mode: 'rwxr-xr-x')
install_data('autotype/carbonian-autologin-test.service', install_dir: get_option('prefix') / 'lib/systemd/system')
