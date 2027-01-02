#!/usr/bin/env bash
# Cloud Run NVIDIA L4 GPU inference for ai-router (scale-to-zero).
#
# There is NO free-tier GPU on GCP. This bills per instance-second
# (~$1.05/hr smallest L4 instance, us-central1 list 2027-01-02)
# against the $100/mo Ultra credits. Spend guards: min-instances 0,
# max-instances 1, router-side daily cap (GCP_GPU_DAILY_CAP_USD,
# default $3). No PAYG top-ups: keep billing budget alert at $100.
#
# Prerequisites (one-time, Drew console sign-in): in the GCP project,
# enable Service Usage API first, then Cloud Run Admin API +
# Artifact Registry API, and confirm the billing account carries the
# Ultra credits. Until Service Usage is enabled every API call 403s
# (verified 2027-01-02 with the vault service account).
#
# Usage: GCP_PROJECT=<project> GCP_GPU_TOKEN=<shared-secret> ./deploy.sh [decision|embed|rerank]
set -euo pipefail
: "${GCP_PROJECT:?set GCP_PROJECT}"
: "${GCP_GPU_TOKEN:?set GCP_GPU_TOKEN (vLLM api key; file by name in vault)}"
REGION="${GCP_REGION:-us-central1}"
KIND="${1:-decision}"
case "$KIND" in
decision)
  SERVICE=ai-router-gpu
  MODEL="${GCP_GPU_MODEL:-Qwen/Qwen3-4B-Instruct-2507}"
  EXTRA=""
  ;;
embed)
  SERVICE=ai-router-gpu-embed
  MODEL="${GCP_GPU_EMBED_MODEL:-Snowflake/snowflake-arctic-embed-m-v2.0}"
  EXTRA="--task embed"
  ;;
rerank)
  SERVICE=ai-router-gpu-rerank
  MODEL="${GCP_GPU_RERANK_MODEL:-BAAI/bge-reranker-base}"
  EXTRA="--task score"
  ;;
*)
  echo "kind must be decision|embed|rerank" >&2
  exit 2
  ;;
esac
gcloud services enable run.googleapis.com artifactregistry.googleapis.com \
  --project "$GCP_PROJECT"
gcloud run deploy "$SERVICE" \
  --project "$GCP_PROJECT" --region "$REGION" \
  --image vllm/vllm-openai:latest \
  --gpu 1 --gpu-type nvidia-l4 --cpu 4 --memory 16Gi \
  --min-instances 0 --max-instances 1 --concurrency 8 \
  --timeout 600 --port 8000 --allow-unauthenticated \
  --args="--model,$MODEL,--api-key,$GCP_GPU_TOKEN,--host,0.0.0.0,--port,8000${EXTRA:+,$EXTRA}" \
  --set-env-vars "HF_HUB_ENABLE_HF_TRANSFER=1"
echo "Endpoint:"
gcloud run services describe "$SERVICE" --project "$GCP_PROJECT" \
  --region "$REGION" --format 'value(status.url)'
echo "Then set Worker secrets by name: GCP_GPU_ENDPOINT=<url> GCP_GPU_TOKEN=<same secret>"
echo "(embed/rerank services: GCP_GPU_EMBED_ENDPOINT / GCP_GPU_RERANK_ENDPOINT)"
