#!/usr/bin/env bash
# Collects the program's texts in ecumene.pot and brings every translation up to date with them.
set -e
cd "$(dirname "$0")/.."
git ls-files 'crates/atlas-app/src/*.rs' | LC_ALL=C sort |
  xgettext --files-from=- --language=Rust --from-code=UTF-8 --keyword=tr --keyword=trf \
    --add-comments=Translators --package-name=ecumene --output=po/ecumene.pot
for po in po/*.po; do
  [ -e "$po" ] || continue
  msgmerge --quiet --update --backup=none "$po" po/ecumene.pot
done
