#!/bin/sh
# SPDX-License-Identifier: FSL-1.1-ALv2
# Paseo calls this with the service name and reads one port from stdout.

set -eu

bindport reserve "$1" >/dev/null
exec bindport port "$1"
