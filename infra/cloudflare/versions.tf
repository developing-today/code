terraform {
  required_version = ">= 1.5"

  required_providers {
    cloudflare = {
      source  = "cloudflare/cloudflare"
      version = "~> 5.0"
    }
  }

  # Remote state stored in Cloudflare R2 via the S3-compatible backend.
  # Bucket and endpoint configuration are supplied via backend-r2.hcl.example
  # (or .github/workflows/tofu-cloudflare.yml with vars.CLOUDFLARE_TFSTATE_BUCKET
  # and R2 credentials from Fleet/BWS).
  backend "s3" {}
}

# The provider reads its API token from the CLOUDFLARE_API_TOKEN
# environment variable. Never put a token in this root.
provider "cloudflare" {}

variable "cloudflare_account_id" {
  description = "Fleet Cloudflare account (developing-today)."
  type        = string
  default     = "234b866b99ce2b142d7963d8d139cbfa"
}
