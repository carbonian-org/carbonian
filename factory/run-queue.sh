#!/bin/bash
# Full Carbonian build queue: 10 concurrent sbuilds, biggest sources first
cd /srv/build && exec parallel -j10 --joblog /srv/build/logs/queue.joblog /srv/build/queue-one.sh {} :::: /srv/build/queue.txt
