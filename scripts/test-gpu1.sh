#!/bin/bash
gpu_run=${GPU_RUN:-$HOME/.agents/bin/gpu-run}
if [ -x "$gpu_run" ]; then
    exec "$gpu_run" 1 -- "$@"
fi
exec "$@"
