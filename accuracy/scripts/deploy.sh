#!/bin/sh
# Calls of programs that are installed on GitHub's Ubuntu runners.
set -e
helm upgrade --install web ./chart --atomic --timeout 5m
helm upgrade web ./chart --force
helm registry login ghcr.io --username bot
gh release list --limit 5
yq -i '.image.tag = strenv(TAG)' values.yaml
kubectl rollout status deployment/web
