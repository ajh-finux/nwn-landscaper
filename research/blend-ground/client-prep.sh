#!/usr/bin/env bash
# SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
# SPDX-License-Identifier: GPL-3.0-or-later
# client-prep.sh TAG AREA: that export's haks and module into the client's user folder, OnClientEnter set to ls_tour.
set -euo pipefail
W=$(cd "$(dirname "$0")/.." && pwd); C=$W/client/user; tag=$1 area=$2
H=$W/out-$tag/$area/home
# (the client plays the module copy it left in currentgame over the new one)
rm -f "$C/currentgame/"*.mod
find "$C/hak" "$C/modules" -maxdepth 1 \( -name '*.hak' -o -name '*.mod' \) -delete
cp "$H"/hak/*.hak "$C/hak/"
w=$(mktemp -d "$W/modwork.XXXX"); cd "$w"
nwn_erf -x -f "$H"/modules/*.mod > /dev/null
nwn_gff -i module.ifo -o module.json
python3 - <<'PY'
import json; d=json.load(open('module.json')); d['Mod_OnClientEntr']={'type':'resref','value':'ls_tour'}; json.dump(d,open('module.json','w'))
print([h['Mod_Hak']['value'] for h in d.get('Mod_HakList',{}).get('value',[])])
PY
nwn_gff -i module.json -o module.ifo && rm module.json
cp "$W/ncs/ls_tour.ncs" .
nwn_erf -c -e MOD -f "$C/modules/lsshow.mod" ./* > /dev/null
cd "$W" && rm -r "$w"
ls -la "$C/hak" "$C/modules"
