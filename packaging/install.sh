#!/usr/bin/env bash
# Installs the Padisah FX plugins from this folder for the current user
# (Linux and macOS). Windows: copy the .clap and .vst3 folders by hand, see
# the README.
set -euo pipefail
cd "$(dirname "$0")"

if [ "$(uname)" = "Darwin" ]; then
    clap="$HOME/Library/Audio/Plug-Ins/CLAP"
    vst3="$HOME/Library/Audio/Plug-Ins/VST3"
else
    clap="$HOME/.clap"
    vst3="$HOME/.vst3"
fi
mkdir -p "$clap" "$vst3"

for b in *.clap; do
    rm -rf "$clap/$b"
    cp -R "$b" "$clap/"
    echo "  $clap/$b"
done
for b in *.vst3; do
    rm -rf "$vst3/$b"
    cp -R "$b" "$vst3/"
    echo "  $vst3/$b"
done
if [ "$(uname)" = "Darwin" ]; then
    # unsigned builds: let the DAW load them
    xattr -dr com.apple.quarantine "$clap"/Padisah*.clap "$vst3"/Padisah*.vst3 2>/dev/null || true
fi
echo
echo "Done. Rescan plugins in your DAW."
