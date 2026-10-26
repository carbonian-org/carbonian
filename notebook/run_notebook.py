#!/usr/bin/env python3
"""run_notebook.py NOTEBOOK.ipynb [--pause] [--only N,M]

Runs a notebook in the terminal, cell by cell, on the kernel it names: markdown cells are printed as text, code cells
are shown and executed, and the sixel pictures appear where the kernel draws them. --pause waits for Enter between
code cells. Needs python3-jupyter-client and the kernel (python3: python3-ipykernel; ir: r-cran-irkernel).
"""
import json
import os
import sys

from jupyter_client.manager import start_new_kernel

here = os.path.dirname(os.path.abspath(__file__))
args = [a for a in sys.argv[1:] if not a.startswith('--')]
pause = '--pause' in sys.argv
only = None
if '--only' in sys.argv:
    only = {int(n) for n in sys.argv[sys.argv.index('--only') + 1].split(',')}
    args = [a for a in args if not a.replace(',', '').isdigit()]
nb = json.load(open(args[0]))
km, kc = start_new_kernel(kernel_name=nb['metadata']['kernelspec']['name'],
                          extra_arguments=[], env={**os.environ, 'CARBONIAN_NOTEBOOK': here})
bold, dim, off = '\x1b[1m', '\x1b[2m', '\x1b[0m'
n = 0
try:
    for c in nb['cells']:
        src = ''.join(c['source'])
        if c['cell_type'] == 'markdown':
            print('\n' + bold + src + off)
            continue
        n += 1
        if only and n not in only:
            continue
        print(dim + '[%d]' % n + off, src.replace('\n', '\n    '))
        if pause:
            input(dim + '(Enter)' + off)
        kc.execute(src)
        while True:
            m = kc.get_iopub_msg(timeout=120)
            t, d = m['msg_type'], m['content']
            if t == 'stream':
                (sys.stderr if d['name'] == 'stderr' else sys.stdout).write(d['text'])
            elif t in ('execute_result', 'display_data'):
                sys.stdout.write(d['data'].get('text/plain', '') + '\n')
            elif t == 'error':
                sys.stdout.write('\x1b[31m%s: %s\x1b[0m\n' % (d['ename'], d['evalue']))
            elif t == 'status' and d['execution_state'] == 'idle':
                break
        sys.stdout.flush()
finally:
    kc.stop_channels()
    km.shutdown_kernel(now=True)
    sys.stdout.flush()
    os._exit(0)        # skips jupyter_client's noisy __del__ at interpreter exit
