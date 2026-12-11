#!/bin/bash
unset GST_PLUGIN_FEATURE_RANK
gpu_run=${GPU_RUN:-$HOME/.agents/bin/gpu-run}
if [ -x "$gpu_run" ]; then
    exec "$gpu_run" 1 -- "$@"
fi
exec "$@"
