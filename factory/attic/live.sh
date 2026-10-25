#!/bin/bash
# Live dashboard: refresh status every 5s
while :; do clear; date '+%H:%M:%S'; /srv/build/status.sh; sleep 5; done
