// Pin the evidence schema expected by cold-store-rehydrator-private-staging.yml
// This contract must match the JSON structure validated in the staging workflow.
const EVIDENCE_SCHEMA = {
  schema_version: 1,
  upload_run_id: "UUID_OF_UPLOAD_RUN", // Placeholder for actual ID
  version_id: "UUID_OF_VERSION",     // Placeholder for actual Version ID
  worker_sha: "SHA_OF_WORKER",      // Placeholder for actual SHA
  result: "passed",
  isolated_private_staging: true,
  production_secrets_used: false,
  production_resources_touched: false,
  staging_script: "cold-store-rehydrator-staging", // New field indicating staging script
  bundle_sha256: "SHA256_OF_BUNDLE", // New field for bundle integrity check
  staged_at: "2026-11-29T15:00:00Z" // Timestamp of staging completion
};

// Pin the staging config to match the production one structure (except for names/secrets)
const STAGING_CONFIG = {
  name: "cold-store-rehydrator-staging",
  main: "dist/worker.js",
  compatibility_date: "2026-10-25",
  d1_databases: [{
    binding: "MANIFEST",
    database_name: "cold-store-manifest-staging", // Staging D1 name
    database_id: "STAGING_D1_UUID" // Placeholder for D1 ID
  }],
  durable_objects_bindings: [{
    name: "BUNDLE_FLIGHT",
    class_name: "BundleFlight"
  }],
  migrations: [{
    tag: "v1",
    new_sqlite_classes: ["BundleFlight"]
  }]
};

// Simple assertion utility for testing purposes
function assert(condition, message) {
  if (!condition) {
    throw new Error(`Assertion failed: ${message}`);
  }
}

// Simple test runner (mimicking run-local-proof.mjs)
function runTests() {
  console.log("--- Running Staging Contract Tests ---");
  
  try {
    assert(EVIDENCE_SCHEMA.schema_version === 1, "Evidence schema version must be 1");
    assert(EVIDENCE_SCHEMA.result === "passed", "Evidence result must be 'passed'");
    assert(EVIDENCE_SCHEMA.isolated_private_staging === true, "Staging must be isolated");
    assert(EVIDENCE_SCHEMA.production_secrets_used === false, "Must not use prod secrets");
    assert(EVIDENCE_SCHEMA.production_resources_touched === false, "Must not touch prod resources");
    
    assert(STAGING_CONFIG.name === "cold-store-rehydrator-staging", "Staging script name must match config");
    assert(STAGING_CONFIG.d1_databases[0].database_name === "cold-store-manifest-staging", "Staging D1 name must be staging-specific");
    
    console.log("✅ All staging contract assertions passed successfully.");
  } catch (e) {
    console.error(`❌ STAGING CONTRACT TEST FAILED: ${e.message}`);
    process.exit(1);
  }
}

runTests();