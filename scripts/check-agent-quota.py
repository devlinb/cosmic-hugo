#!/usr/bin/env python3
"""Read local quota telemetry; refuse new tasks at 30% remaining or if unknown."""
import json
import sys
from datetime import datetime, timezone
from pathlib import Path

session_root = Path.home() / '.codex/sessions'
candidates = sorted(session_root.rglob('*.jsonl'), key=lambda p: p.stat().st_mtime, reverse=True)[:12]
snapshots = []
for path in candidates:
    try:
        lines = path.read_text().splitlines()
    except OSError:
        continue
    for line in reversed(lines):
        try:
            event = json.loads(line)
            limits = event.get('payload', {}).get('rate_limits')
            primary = (limits or {}).get('primary') or {}
            if primary.get('window_minutes') == 300 and 'used_percent' in primary:
                snapshots.append((event['timestamp'], primary))
                break
        except (ValueError, KeyError, TypeError):
            continue
if not snapshots:
    print('UNKNOWN: no five-hour quota snapshot; do not assign new tasks.')
    sys.exit(3)
stamp, primary = max(snapshots, key=lambda item: item[0])
age = (datetime.now(timezone.utc) - datetime.fromisoformat(stamp.replace('Z', '+00:00'))).total_seconds()
used = float(primary['used_percent'])
print(json.dumps({'timestamp': stamp, 'age_seconds': round(age), 'used_percent': used,
                  'remaining_percent': 100-used, 'pause_new_tasks': used >= 70 or age > 300}))
sys.exit(2 if used >= 70 else 3 if age > 300 else 0)
