#!/bin/sh
set -eu

port="${AWS_EMULATOR_PORT:-9297}"
emulator_dir="${HOME}/.aws/emulator/${port}"
credentials_file="${emulator_dir}/emulator_credentials"
config_file="${emulator_dir}/config"
ca_file="${emulator_dir}/ca.pem"
endpoint="https://127.0.0.1:${port}"

if [ "$#" -eq 0 ]; then
    set -- aws sts get-caller-identity
fi

for file in "$credentials_file" "$config_file" "$ca_file"; do
    if [ ! -r "$file" ]; then
        printf 'AWS Emulator files are missing. Start it with: docker compose -f infra/local/compose.yaml up --build\n' >&2
        exit 1
    fi
done

if ! curl --silent --show-error --fail --cacert "$ca_file" \
    "${endpoint}/__admin/health" >/dev/null; then
    printf 'AWS Emulator is not healthy at %s. Start it with: docker compose -f infra/local/compose.yaml up --build\n' "$endpoint" >&2
    exit 1
fi

unset AWS_ACCESS_KEY_ID AWS_SECRET_ACCESS_KEY AWS_SESSION_TOKEN AWS_PROFILE
unset AWS_WEB_IDENTITY_TOKEN_FILE AWS_ROLE_ARN AWS_ROLE_SESSION_NAME
unset AWS_CONTAINER_CREDENTIALS_FULL_URI AWS_CONTAINER_CREDENTIALS_RELATIVE_URI
unset AWS_CONTAINER_AUTHORIZATION_TOKEN AWS_CONTAINER_AUTHORIZATION_TOKEN_FILE
unset AWS_ENDPOINT_URL_APIGATEWAY AWS_ENDPOINT_URL_APIGATEWAYV2 AWS_ENDPOINT_URL_AMPLIFY
unset AWS_ENDPOINT_URL_CLOUDWATCHLOGS AWS_ENDPOINT_URL_DYNAMODB AWS_ENDPOINT_URL_IAM
unset AWS_ENDPOINT_URL_LAMBDA AWS_ENDPOINT_URL_S3 AWS_ENDPOINT_URL_STS

export AWS_ENDPOINT_URL="$endpoint"
export AWS_ENDPOINT_URL_DYNAMODB="$endpoint"
export AWS_SHARED_CREDENTIALS_FILE="$credentials_file"
export AWS_CONFIG_FILE="$config_file"
export AWS_CA_BUNDLE="$ca_file"
export SSL_CERT_FILE="$ca_file"
export AWS_EC2_METADATA_DISABLED=true
export AWS_DISABLE_HOST_PREFIX_INJECTION=true
export AWS_REGION="${AWS_REGION:-us-west-2}"
export AWS_DEFAULT_REGION="$AWS_REGION"

exec "$@"
