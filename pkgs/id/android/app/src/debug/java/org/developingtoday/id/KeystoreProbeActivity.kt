package org.developingtoday.id

import android.app.Activity
import android.os.Build
import android.os.Bundle
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyInfo
import android.security.keystore.KeyProperties
import android.util.Log
import org.json.JSONObject
import java.security.KeyFactory
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.MessageDigest
import java.security.Signature
import java.security.spec.ECGenParameterSpec
import java.security.spec.X509EncodedKeySpec

/**
 * Debug-only probe for #22205: can Android Keystore make an Ed25519 key on
 * this device and sign and verify with it? The enrollment spike's API 33
 * verdict was read from documentation; this produces the record that
 * `scripts/android_keystore_ed25519_evidence.py` judges. It logs one line,
 * `record {json}`, under [TAG], deletes the probe key and finishes.
 */
class KeystoreProbeActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        Log.i(TAG, "record " + probe())
        finish()
    }

    companion object {
        const val TAG = "IdKeystoreProbe"
        private const val ALIAS = "id-enrollment-probe"
        private const val PROVIDER = "AndroidKeyStore"

        fun probe(): JSONObject {
            val record = JSONObject()
                .put("algorithm", "Ed25519")
                .put("api_level", Build.VERSION.SDK_INT)
                .put("alias", ALIAS)
                .put("device_kind", if (isEmulator()) "emulator" else "real")
                .put("device", "${Build.MANUFACTURER} ${Build.MODEL}")
                .put("keystore_backed", false)
                .put("sign_verify_ok", false)
            val store = try {
                KeyStore.getInstance(PROVIDER).apply { load(null) }
            } catch (error: Exception) {
                return record.put("error", describe(error))
            }
            var step = "generate"
            try {
                store.deleteEntry(ALIAS)
                val generator = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, PROVIDER)
                generator.initialize(
                    KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_SIGN or KeyProperties.PURPOSE_VERIFY)
                        .setAlgorithmParameterSpec(ECGenParameterSpec("ed25519"))
                        .setDigests(KeyProperties.DIGEST_NONE)
                        .build(),
                )
                val pair = generator.generateKeyPair()
                // Record what Keystore made before using it, so a later step's
                // failure does not hide whether the key exists and where it lives.
                // A Keystore key never hands out its private bytes.
                record.put("keystore_backed", store.containsAlias(ALIAS) && pair.private.encoded == null)
                    .put("public_key_algorithm", pair.public.algorithm)
                    .put("public_key_sha256", sha256(pair.public.encoded))
                securityLevel(pair.private)?.let { (level, software) ->
                    record.put("security_level", level).put("software_fallback", software)
                }

                step = "sign"
                val message = "id keystore probe #22205".toByteArray()
                val signature = Signature.getInstance("Ed25519").run {
                    initSign(pair.private)
                    update(message)
                    sign()
                }
                record.put("signature_bytes", signature.size)

                // Keystore signs but does not verify with its own EdEC public key
                // class ("No installed provider supports this key" on API 34 and
                // 35 emulators, run 51923723837), so verify the way a peer would:
                // with a public key rebuilt from its X.509 encoding.
                step = "verify"
                val public = KeyFactory.getInstance("Ed25519")
                    .generatePublic(X509EncodedKeySpec(pair.public.encoded))
                val verifier = Signature.getInstance("Ed25519")
                val verified = verifier.run {
                    initVerify(public)
                    update(message)
                    verify(signature)
                }
                record.put("sign_verify_ok", verified).put("verify_provider", verifier.provider.name)
            } catch (error: Exception) {
                record.put("error_step", step).put("error", describe(error))
            } finally {
                runCatching { store.deleteEntry(ALIAS) }
            }
            return record
        }

        /** The key's security level and whether that level is software only. */
        private fun securityLevel(key: java.security.PrivateKey): Pair<String, Boolean>? = runCatching {
            val info = KeyFactory.getInstance(key.algorithm, PROVIDER).getKeySpec(key, KeyInfo::class.java)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                when (info.securityLevel) {
                    KeyProperties.SECURITY_LEVEL_SOFTWARE -> "software" to true
                    KeyProperties.SECURITY_LEVEL_TRUSTED_ENVIRONMENT -> "trusted_environment" to false
                    KeyProperties.SECURITY_LEVEL_STRONGBOX -> "strongbox" to false
                    KeyProperties.SECURITY_LEVEL_UNKNOWN_SECURE -> "unknown_secure" to false
                    else -> "unknown" to false
                }
            } else {
                @Suppress("DEPRECATION")
                if (info.isInsideSecureHardware) "secure_hardware" to false else "software" to true
            }
        }.getOrNull()

        private fun isEmulator(): Boolean =
            Build.FINGERPRINT.startsWith("generic") ||
                Build.FINGERPRINT.contains("emulator") ||
                Build.HARDWARE == "goldfish" ||
                Build.HARDWARE == "ranchu" ||
                Build.PRODUCT.contains("sdk")

        private fun sha256(bytes: ByteArray?): String =
            MessageDigest.getInstance("SHA-256").digest(bytes ?: ByteArray(0))
                .joinToString("") { "%02x".format(it) }

        private fun describe(error: Throwable): String =
            "${error.javaClass.simpleName}: ${error.message.orEmpty()}".take(300)
    }
}
