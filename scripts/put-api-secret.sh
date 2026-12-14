#!/usr/bin/env bash
# Puts the Stackspan API's secret settings into the AWS Secrets Manager secret
# that Terraform created (output `api_secret_arn`).
#
# Values are read from services/api/.env and the GitHub App's .pem file and
# piped straight to the AWS CLI: they never appear in arguments, shell history,
# Terraform state or this script's output.
#
#   scripts/put-api-secret.sh "$(terraform -chdir=infra/terraform output -raw api_secret_arn)"
#
# ENV_FILE overrides the settings file. Uses your normal AWS CLI profile.
set -euo pipefail

secret_arn="${1:-}"
if [[ -z "$secret_arn" ]]; then
  echo "usage: $0 <api_secret_arn>" >&2
  exit 2
fi
# The CLI's default region may not be the one Terraform used: take it from the
# ARN (arn:aws:secretsmanager:<region>:<account>:secret:<name>).
region="$(cut -d: -f4 <<<"$secret_arn")"
if [[ "$secret_arn" != arn:aws*:secretsmanager:* || -z "$region" ]]; then
  echo "not a Secrets Manager ARN: $secret_arn" >&2
  exit 2
fi
for tool in aws jq; do
  command -v "$tool" >/dev/null || { echo "$tool is required" >&2; exit 1; }
done

root="$(cd "$(dirname "$0")/.." && pwd)"
env_file="${ENV_FILE:-$root/services/api/.env}"
[[ -f "$env_file" ]] || { echo "$env_file not found: copy services/api/.env.example first" >&2; exit 1; }

# Reads NAME=value from the file without sourcing it (nothing in it runs).
setting() {
  local line
  line="$(grep -E "^$1=" "$env_file" | tail -n 1 || true)"
  line="${line#*=}"
  line="${line%\"}"; line="${line#\"}"
  printf '%s' "$line"
}

client_secret="$(setting GITHUB_CLIENT_SECRET)"
webhook_secret="$(setting GITHUB_WEBHOOK_SECRET)"
session_secret="$(setting SESSION_SECRET)"
key_path="$(setting GITHUB_APP_PRIVATE_KEY_PATH)"
key_path="${key_path/#\~/$HOME}"

missing=()
[[ -n "$client_secret" ]] || missing+=(GITHUB_CLIENT_SECRET)
[[ -n "$webhook_secret" ]] || missing+=(GITHUB_WEBHOOK_SECRET)
# Required on Lambda: every instance must sign sessions with the same key.
(( ${#session_secret} >= 32 )) || missing+=("SESSION_SECRET (32+ characters: openssl rand -hex 32)")
[[ -f "$key_path" ]] || missing+=("GITHUB_APP_PRIVATE_KEY_PATH (a readable .pem file)")
if (( ${#missing[@]} )); then
  printf 'Set these in %s first:\n' "$env_file" >&2
  printf '  %s\n' "${missing[@]}" >&2
  exit 1
fi

# Built from environment variables and the key file, so no value is ever a
# command-line argument visible to other processes.
CLIENT_SECRET="$client_secret" WEBHOOK_SECRET="$webhook_secret" SESSION_SECRET_VALUE="$session_secret" \
  jq -n --rawfile key "$key_path" '{
    GITHUB_CLIENT_SECRET: env.CLIENT_SECRET,
    GITHUB_APP_PRIVATE_KEY: $key,
    GITHUB_WEBHOOK_SECRET: env.WEBHOOK_SECRET,
    SESSION_SECRET: env.SESSION_SECRET_VALUE
  }' |
  aws secretsmanager put-secret-value \
    --region "$region" \
    --secret-id "$secret_arn" \
    --secret-string file:///dev/stdin \
    --query VersionId --output text >/dev/null

echo "Updated $secret_arn. New Lambda instances read it on start; to pick it up now, publish the function again (terraform apply after a rebuild) or update any setting."
