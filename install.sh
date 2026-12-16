#!/bin/sh
# Installs the built plugin without touching the copy Bitwig may have loaded:
# write to a temporary name, then swap it in with a rename. Overwriting a
# loaded plugin in place crashes the running instance.
set -e
cd "$(dirname "$0")/target/bundled"
mkdir -p ~/.clap ~/.vst3
cp "Glide Grain.clap" ~/.clap/".Glide Grain.clap.new" && mv -f ~/.clap/".Glide Grain.clap.new" ~/.clap/"Glide Grain.clap"
rm -rf ~/.vst3/".Glide Grain.vst3.new" && cp -r "Glide Grain.vst3" ~/.vst3/".Glide Grain.vst3.new"
rm -rf ~/.vst3/".Glide Grain.vst3.old"
[ -e ~/.vst3/"Glide Grain.vst3" ] && mv ~/.vst3/"Glide Grain.vst3" ~/.vst3/".Glide Grain.vst3.old"
mv ~/.vst3/".Glide Grain.vst3.new" ~/.vst3/"Glide Grain.vst3"
echo "Installed Glide Grain (restart Bitwig or re-add the plugin to use the new version)"
