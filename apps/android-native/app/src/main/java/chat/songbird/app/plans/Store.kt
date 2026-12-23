package chat.songbird.app.plans

import android.app.Activity
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.hex
import chat.songbird.core.PayEvery
import chat.songbird.core.PlanKind
import chat.songbird.core.StorePurchase
import com.android.billingclient.api.AcknowledgePurchaseParams
import com.android.billingclient.api.BillingClient
import com.android.billingclient.api.BillingClient.BillingResponseCode
import com.android.billingclient.api.BillingClientStateListener
import com.android.billingclient.api.BillingFlowParams
import com.android.billingclient.api.BillingResult
import com.android.billingclient.api.PendingPurchasesParams
import com.android.billingclient.api.ProductDetails
import com.android.billingclient.api.Purchase
import com.android.billingclient.api.QueryProductDetailsParams
import com.android.billingclient.api.QueryPurchasesParams
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withTimeoutOrNull
import java.math.BigDecimal
import java.math.RoundingMode
import java.security.MessageDigest
import kotlin.coroutines.resume

/**
 * Google Play's side of a plan: Play Billing sells it with Play's own sheet,
 * and the purchase token goes to the core, which hands it to Songbird's billing service for
 * anonymous tokens. Google knows the payment, never the account (no obfuscated account or
 * profile id); billing knows the payment's proof, never the card.
 *
 * Billing verifies the token and acknowledges the purchase with Google itself; this app
 * acknowledges too, but only after the core redeemed it, in case billing's acknowledgement didn't
 * take. A purchase counts as finished here only once the core has redeemed it (its token's hash
 * kept on this device), so one that billing didn't take (offline, the server down) is redeemed
 * again at the next start, as iOS's unfinished transactions are. Pending purchases that complete
 * while the app runs arrive through the purchases listener and are redeemed the same way.
 */
object PlayStore {
    /** The four products, as the Play Console sells them (the same IDs in the App Store). */
    enum class Item(val id: String, val plan: PlanKind, val every: PayEvery) {
        PlusMonth("plus.monthly", PlanKind.PLUS, PayEvery.MONTH),
        PlusYear("plus.yearly", PlanKind.PLUS, PayEvery.YEAR),
        FamilyMonth("family.monthly", PlanKind.FAMILY, PayEvery.MONTH),
        FamilyYear("family.yearly", PlanKind.FAMILY, PayEvery.YEAR);

        companion object {
            fun of(plan: PlanKind, every: PayEvery): Item = entries.first { it.plan == plan && it.every == every }
            fun byId(id: String): Item? = entries.firstOrNull { it.id == id }
        }
    }

    enum class Loading { Loading, Loaded, Unavailable }

    var loading by mutableStateOf(Loading.Loading); private set
    var products by mutableStateOf<Map<Item, ProductDetails>>(emptyMap()); private set
    /** The subscription this Google account pays now, if any (any device's purchase). */
    var current by mutableStateOf<Item?>(null); private set
    /** It renews at the end of the period (`false`: cancelled in Google Play). */
    var renews by mutableStateOf(true); private set
    var buying by mutableStateOf(false); private set
    /** Why Google Play can't sell here, in plain words (no Play Store, not signed in, …). */
    var problem by mutableStateOf<String?>(null); private set

    private var client: BillingClient? = null
    private var started = false
    /** One connection attempt at a time (the start, a page's load and a buy can overlap). */
    private val connecting = Mutex()
    /** The buy waiting for Play's answer. */
    private var waiting: CompletableDeferred<Pair<BillingResult, List<Purchase>?>>? = null

    private const val REDEEMED = "playRedeemed"

    // MARK: Starting

    /** Connects to Play and redeems any purchase the core hasn't yet. Later calls do nothing. */
    fun start() {
        if (started) return
        started = true
        AppModel.scope.launch {
            refreshCurrent()
        }
    }

    /**
     * The client, connected; null (with `problem` said) when Play isn't on this device, isn't
     * signed in, or doesn't answer.
     */
    private suspend fun connect(): BillingClient? = connecting.withLock { connectNow() }

    private suspend fun connectNow(): BillingClient? {
        client?.let { if (it.isReady) return it }
        val c = client ?: BillingClient.newBuilder(AppModel.app)
            .setListener { result, list -> updated(result, list) }
            .enablePendingPurchases(PendingPurchasesParams.newBuilder().enableOneTimeProducts().enablePrepaidPlans().build())
            .enableAutoServiceReconnection()
            .build()
            .also { client = it }
        val result = withTimeoutOrNull(10_000) {
            suspendCancellableCoroutine { cont ->
                c.startConnection(object : BillingClientStateListener {
                    override fun onBillingSetupFinished(r: BillingResult) {
                        if (cont.isActive) cont.resume(r)
                    }

                    override fun onBillingServiceDisconnected() {}
                })
            }
        }
        return when (result?.responseCode) {
            BillingResponseCode.OK -> {
                problem = null
                c
            }
            BillingResponseCode.BILLING_UNAVAILABLE ->
                null.also { problem = "Google Play isn't available on this device, or you're not signed in to it. Plans are sold through Google Play." }
            // SERVICE_TIMEOUT is no longer returned: Play Billing reports SERVICE_UNAVAILABLE instead.
            null, BillingResponseCode.SERVICE_UNAVAILABLE, BillingResponseCode.SERVICE_DISCONNECTED ->
                null.also { problem = "Google Play isn't answering on this device. Check that the Play Store is installed and you're signed in." }
            else -> null.also { problem = "Google Play couldn't be reached (${result.responseCode})." }
        }
    }

    // MARK: Products

    /** Reads the products and this Google account's subscription. */
    suspend fun load() {
        start()
        // While Plus is free for testers nothing is sold: no products are asked for.
        // A purchase already made is still read, so restore and manage keep working.
        if (Testing.on) {
            refreshCurrent()
            return
        }
        if (loading == Loading.Loaded && products.isNotEmpty()) {
            refreshCurrent()
            return
        }
        val c = connect()
        if (c == null) {
            loading = Loading.Unavailable
            return
        }
        val params = QueryProductDetailsParams.newBuilder()
            .setProductList(Item.entries.map {
                QueryProductDetailsParams.Product.newBuilder().setProductId(it.id).setProductType(BillingClient.ProductType.SUBS).build()
            })
            .build()
        val found = try {
            playQuery<List<ProductDetails>> { done ->
                c.queryProductDetailsAsync(params) { result, details ->
                    done(details.productDetailsList, queryError(result))
                }
            }
        } catch (e: StoreProblem) {
            problem = e.message
            loading = Loading.Unavailable
            return
        }
        problem = null
        products = found.mapNotNull { d -> Item.byId(d.productId)?.let { it to d } }
            .filter { (_, d) -> offer(d) != null }
            .toMap()
        if (products.isEmpty()) {
            loading = Loading.Unavailable
            if (problem == null) problem = "Google Play isn't selling Songbird's plans here right now."
        } else {
            loading = Loading.Loaded
        }
        refreshCurrent()
    }

    /** The base plan's offer (no trial or intro offer): the price shown is the price paid. */
    private fun offer(d: ProductDetails): ProductDetails.SubscriptionOfferDetails? {
        return baseOffer(d.subscriptionOfferDetails) { it.offerId }
    }

    private fun phase(item: Item): ProductDetails.PricingPhase? =
        products[item]?.let(::offer)?.pricingPhases?.pricingPhaseList?.lastOrNull()

    /** The price as Google Play shows it, in the person's currency. */
    fun price(item: Item): String? = phase(item)?.formattedPrice

    /** "€2.99 a month" / "€29.99 a year". */
    fun priceLine(item: Item): String? =
        price(item)?.let { "$it ${if (item.every == PayEvery.MONTH) "a month" else "a year"}" }

    /** What a year costs against twelve months, rounded down: never an invented discount. */
    fun yearlySaving(plan: PlanKind): Int? {
        val m = phase(Item.of(plan, PayEvery.MONTH)) ?: return null
        val y = phase(Item.of(plan, PayEvery.YEAR)) ?: return null
        if (m.priceCurrencyCode != y.priceCurrencyCode || m.priceAmountMicros <= 0) return null
        val twelve = BigDecimal(m.priceAmountMicros).multiply(BigDecimal(12))
        val save = twelve.subtract(BigDecimal(y.priceAmountMicros)).multiply(BigDecimal(100)).divide(twelve, 0, RoundingMode.DOWN).toInt()
        return if (save > 0) save else null
    }

    // MARK: Buying

    enum class Outcome { Bought, Cancelled, Pending }

    /** Buys `item` with Play's sheet, then redeems it. */
    suspend fun buy(activity: Activity, item: Item): Outcome {
        val c = connect() ?: throw StoreProblem(problem ?: StoreProblem.UNAVAILABLE)
        val details = products[item] ?: throw StoreProblem(StoreProblem.UNAVAILABLE)
        val offer = offer(details) ?: throw StoreProblem(StoreProblem.UNAVAILABLE)
        if (Testing.on) throw StoreProblem(Testing.line)
        if (buying) throw StoreProblem("A purchase is already open.")
        buying = true
        try {
            val params = BillingFlowParams.newBuilder()
                .setProductDetailsParamsList(listOf(
                    BillingFlowParams.ProductDetailsParams.newBuilder().setProductDetails(details).setOfferToken(offer.offerToken).build(),
                ))
                .build()
            val answer = CompletableDeferred<Pair<BillingResult, List<Purchase>?>>()
            waiting = answer
            val launched = c.launchBillingFlow(activity, params)
            if (launched.responseCode != BillingResponseCode.OK) {
                waiting = null
                throw StoreProblem(failure(launched))
            }
            val (r, list) = answer.await()
            return when (r.responseCode) {
                BillingResponseCode.OK -> {
                    // A pending purchase for a different product can finish while this
                    // sheet is open. Never report that as a purchase of the selected plan.
                    val mine = list.orEmpty().filter { item.id in it.products }
                    val bought = mine.firstOrNull { it.purchaseState == Purchase.PurchaseState.PURCHASED }
                    if (bought != null) {
                        redeemOrThrow(c, bought)
                        refreshCurrent()
                        Outcome.Bought
                    } else if (mine.any { it.purchaseState == Purchase.PurchaseState.PENDING }) {
                        Outcome.Pending
                    } else {
                        refreshCurrent()
                        throw StoreProblem("Google Play didn't confirm this plan. Check your subscriptions before trying again.")
                    }
                }
                BillingResponseCode.USER_CANCELED -> Outcome.Cancelled
                // Already paid for with this Google account: take it here, as Restore would.
                BillingResponseCode.ITEM_ALREADY_OWNED -> {
                    val owned = currentPurchase(purchases(c).filter { item.id in it.products })
                        ?: throw StoreProblem(failure(r))
                    redeemOrThrow(c, owned)
                    refreshCurrent()
                    Outcome.Bought
                }
                else -> throw StoreProblem(failure(r))
            }
        } finally {
            waiting = null
            buying = false
        }
    }

    /**
     * Restore purchases: asks Play for this Google account's subscriptions, then redeems the
     * newest current one. `false` when this Google account has none.
     */
    suspend fun restore(): Boolean {
        val c = connect() ?: throw StoreProblem(problem ?: StoreProblem.UNAVAILABLE)
        val newest = currentPurchase(purchases(c))
        if (newest == null) {
            updateCurrent(null)
            return false
        }
        redeemOrThrow(c, newest)
        refreshCurrent()
        return true
    }

    /** Play's subscription page for this app (the current product's, when there is one). */
    fun manageUrl(): String {
        val sku = current?.id
        return if (sku != null) {
            "https://play.google.com/store/account/subscriptions?sku=$sku&package=${AppModel.app.packageName}"
        } else {
            "https://play.google.com/store/account/subscriptions"
        }
    }

    // MARK: Private

    private fun ours(p: Purchase) = p.products.any { Item.byId(it) != null }

    private fun queryError(result: BillingResult): String? =
        if (result.responseCode == BillingResponseCode.OK) null else failure(result)

    private suspend fun purchases(c: BillingClient): List<Purchase> = playQuery { done ->
        c.queryPurchasesAsync(QueryPurchasesParams.newBuilder().setProductType(BillingClient.ProductType.SUBS).build()) { r, list ->
            done(list, queryError(r))
        }
    }

    private fun currentPurchase(list: List<Purchase>): Purchase? =
        list.filter { it.purchaseState == Purchase.PurchaseState.PURCHASED && ours(it) }
            .maxByOrNull { it.purchaseTime }

    suspend fun refreshCurrent() {
        val c = connect() ?: return
        val list = try {
            purchases(c)
        } catch (_: StoreProblem) {
            // A failed refresh says nothing about the previous subscription.
            return
        }
        updateCurrent(currentPurchase(list))
        for (p in list) {
            if (p.purchaseState == Purchase.PurchaseState.PURCHASED && ours(p) && !redeemed(p)) {
                retryRedemption(c, p)
            }
        }
    }

    private fun updateCurrent(newest: Purchase?) {
        current = newest?.products?.firstNotNullOfOrNull { Item.byId(it) }
        renews = newest?.isAutoRenewing ?: true
    }

    /** Play's answer to a buy, or a pending purchase that completed while the app runs. */
    private fun updated(result: BillingResult, list: List<Purchase>?) {
        val w = waiting
        if (w != null) {
            waiting = null
            w.complete(result to list)
            return
        }
        if (result.responseCode != BillingResponseCode.OK) return
        val c = client ?: return
        AppModel.scope.launch {
            for (p in list.orEmpty()) {
                if (p.purchaseState == Purchase.PurchaseState.PURCHASED && ours(p) && !redeemed(p)) {
                    retryRedemption(c, p)
                }
            }
            refreshCurrent()
        }
    }

    private val redemption = Mutex()

    private suspend fun retryRedemption(c: BillingClient, p: Purchase) {
        try {
            redeemOrThrow(c, p, automatic = true)
        } catch (e: kotlinx.coroutines.CancellationException) {
            throw e
        } catch (_: Exception) {
            // Still unredeemed. A later plan refresh will try again.
        }
    }

    /**
     * Hands Play's token to the core, which has billing verify it; then (only then) marks it
     * redeemed here and acknowledges it if billing's acknowledgement hasn't shown up yet.
     */
    private suspend fun redeemOrThrow(c: BillingClient, p: Purchase, automatic: Boolean = false) = redemption.withLock {
        if (automatic && redeemed(p)) return@withLock
        val core = AppModel.core ?: throw StoreProblem("Songbird is still starting.")
        core.useStorePurchase(StorePurchase.Google(p.purchaseToken))
        markRedeemed(p)
        if (!p.isAcknowledged) {
            withTimeoutOrNull(10_000) {
                suspendCancellableCoroutine { cont ->
                    c.acknowledgePurchase(AcknowledgePurchaseParams.newBuilder().setPurchaseToken(p.purchaseToken).build()) {
                        if (cont.isActive) cont.resume(Unit)
                    }
                }
            }
        }
        runCatching { core.refreshPlan() }
        Unit
    }

    /** Only a hash of the token is kept: the token itself is billing's proof, not this list's. */
    private fun key(p: Purchase): String =
        MessageDigest.getInstance("SHA-256").digest(p.purchaseToken.toByteArray()).hex().take(32)

    private fun redeemed(p: Purchase): Boolean =
        AppModel.prefs.getStringSet(REDEEMED, emptySet())!!.contains(key(p))

    private fun markRedeemed(p: Purchase) {
        val now = AppModel.prefs.getStringSet(REDEEMED, emptySet())!!.toMutableSet()
        now += key(p)
        AppModel.prefs.edit().putStringSet(REDEEMED, now).apply()
    }

    private fun failure(r: BillingResult): String = when (r.responseCode) {
        BillingResponseCode.BILLING_UNAVAILABLE -> "Google Play isn't available on this device, or you're not signed in to it."
        BillingResponseCode.ITEM_UNAVAILABLE -> StoreProblem.UNAVAILABLE
        BillingResponseCode.NETWORK_ERROR, BillingResponseCode.SERVICE_UNAVAILABLE ->
            "Google Play couldn't be reached. Check your connection and try again."
        BillingResponseCode.ITEM_ALREADY_OWNED -> "This Google account already has this plan."
        else -> "Google Play couldn't finish the purchase (${r.responseCode})."
    }
}

/** A store or core failure in a screen's words. */
internal fun explainStore(e: Throwable): String =
    if (e is StoreProblem) e.message ?: StoreProblem.UNAVAILABLE else chat.songbird.app.core.explain(e)
