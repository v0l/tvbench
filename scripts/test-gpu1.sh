#!/bin/bash
unset TVBENCH_DECODE
export TVBENCH_REAL_DECODE=1
gpu_run=${GPU_RUN:-$HOME/.agents/bin/gpu-run}
if [ -x "$gpu_run" ]; then
    exec "$gpu_run" 1 -- "$@"
fi
exec "$@"
