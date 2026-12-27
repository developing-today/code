terraform {
  required_version = ">= 1.5"

  required_providers {
    cloudflare = {
      source  = "cloudflare/cloudflare"
      version = "~> 5.0"
    }
  }

  # Local state for now, mirroring infra/dns (which keeps an encrypted
  # state file in-repo). State files are gitignored here; see README.md.
  backend "local" {}
}

# The provider reads its API token from the CLOUDFLARE_API_TOKEN
# environment variable. Never put a token in this root.
provider "cloudflare" {}

variable "cloudflare_account_id" {
  description = "Fleet Cloudflare account (developing-today)."
  type        = string
  default     = "234b866b99ce2b142d7963d8d139cbfa"
}
