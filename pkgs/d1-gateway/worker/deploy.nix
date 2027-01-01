{
  writeShellApplication,
  curl,
  git,
  jq,
  nodejs,
  python3,
  cf,
  d1Gateway,
}:
# Deploys d1-gateway through the shared staged-version release gate:
# keep the current version at 100%, stage the candidate at 0%, verify
# /version reports the merge commit, then promote the candidate to 100%.
writeShellApplication {
  name = "d1-gateway-deploy";
  runtimeInputs = [
    curl
    git
    jq
    nodejs
    python3
    cf
  ];
  text = ''
    export D1_GATEWAY_PKG="${d1Gateway}"
    export D1_GATEWAY_CF_MODULE="${cf}/lib/node_modules/cf"
    exec bash ${./deploy.sh} "$@"
  '';
}
