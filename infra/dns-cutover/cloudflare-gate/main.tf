# Cloudflare half of the nameserver switcher pair: the activation gate.
#
# After the Porkbun half (../porkbun-ns) flips the delegation, this
# root is the gate every post-flip apply waits on. Its apply does
# nothing but read both zones and assert — via lifecycle preconditions
# that fail the apply — that Cloudflare reports both zones "active".
# Post-flip work (infra/cloudflare with workers.tf and the PKI R2
# custom domain) must not be applied until this root applies clean.
#
# The provider reads its token from CLOUDFLARE_API_TOKEN in the
# environment (vault name: cloudflare.api-token-account-wide).

terraform {
  required_version = ">= 1.5"

  required_providers {
    cloudflare = {
      source  = "cloudflare/cloudflare"
      version = "~> 5.0"
    }
  }

  backend "local" {}
}

provider "cloudflare" {}

variable "cloudflare_account_id" {
  description = "Fleet Cloudflare account (developing-today)."
  type        = string
  default     = "234b866b99ce2b142d7963d8d139cbfa"
}

data "cloudflare_zone" "developing_today" {
  zone_id = "8c2b73848a55fdda0291aabb9fd5d4f5"
}

data "cloudflare_zone" "developing_today_com" {
  zone_id = "6b678e8383852b0c872e87539eea2f2c"
}

resource "terraform_data" "activation_gate" {
  lifecycle {
    precondition {
      condition     = data.cloudflare_zone.developing_today.status == "active"
      error_message = "developing.today is not active on Cloudflare yet (status: ${data.cloudflare_zone.developing_today.status}). Do not proceed with post-flip applies."
    }
    precondition {
      condition     = data.cloudflare_zone.developing_today_com.status == "active"
      error_message = "developing-today.com is not active on Cloudflare yet (status: ${data.cloudflare_zone.developing_today_com.status}). Do not proceed with post-flip applies."
    }
  }
}

output "developing_today_status" {
  value = data.cloudflare_zone.developing_today.status
}

output "developing_today_com_status" {
  value = data.cloudflare_zone.developing_today_com.status
}

output "developing_today_name_servers" {
  value = data.cloudflare_zone.developing_today.name_servers
}

output "developing_today_com_name_servers" {
  value = data.cloudflare_zone.developing_today_com.name_servers
}
