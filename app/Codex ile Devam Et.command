#!/bin/sh
set -eu

cd "$(dirname "$0")"

session_id=$(/usr/bin/plutil -extract agent_session raw -expect string -o - ../craft.json 2>/dev/null) || session_id=
if [ "${#session_id}" -ne 36 ] ||
    ! printf '%s\n' "$session_id" | /usr/bin/grep -Exq '[0-9a-fA-F]{8}(-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}'; then
    printf '%s\n' 'Bu proje için kayıtlı bir Codex sohbeti bulunamadı.' >&2
    exit 1
fi

if ! /usr/bin/open "codex://threads/$session_id"; then
    printf '%s\n' 'Sohbet açılamadı. Mac’te ChatGPT uygulamasında Codex’in kullanılabildiğini kontrol et.' >&2
    exit 1
fi
