#!/bin/bash
# Second wave: sources installed on the Pi outside the Lite manifest (queue2.txt), 8 at a time.
cd /srv/build && exec parallel -j8 --joblog /srv/build/logs/queue2.joblog /srv/build/retry.sh {} :::: /srv/build/queue2.txt
