import Currency

## Auction house supporting timed listings, minimum bid increments, instant buyout,
## automatic bidder escrow and outbid refund calculation, listing/sale fee basis points,
## expiry settlement, and deterministic search/filter by tag and max price.
Auction := {}.{
    FeeConfig : {
        listing_fee_bps : U64,
        sale_fee_bps : U64,
        fee_account : Str,
        escrow_account : Str,
    }

    Status : [Active, Sold, Buyout, ExpiredUnsold, Cancelled]

    Listing : {
        id : U64,
        seller : Str,
        item_id : Str,
        tags : List(Str),
        currency : Str,
        start_price : U64,
        min_increment : U64,
        buyout_price : U64,
        starts_at : U64,
        ends_at : U64,
        listing_fee_paid : U64,
        high_bidder : Str,
        high_bid : U64,
        status : Status,
    }

    CreateParams : {
        seller : Str,
        item_id : Str,
        tags : List(Str),
        currency : Str,
        start_price : U64,
        min_increment : U64,
        buyout_price : U64,
        starts_at : U64,
        ends_at : U64,
    }

    Refund : {
        bidder : Str,
        currency : Str,
        amount : U64,
    }

    FeeSplit : {
        gross : U64,
        fee : U64,
        net : U64,
    }

    BidOutcome : {
        house : House,
        listing : Listing,
        escrowed : U64,
        refund : Refund,
    }

    Settlement : {
        house : House,
        listing : Listing,
        sale_price : U64,
        sale_fee : U64,
        seller_proceeds : U64,
        winner : Str,
    }

    Filter : {
        tag : Str,
        currency : Str,
        max_price : U64,
        only_active : Bool,
    }

    House : {
        bank : Currency.Bank,
        fees : FeeConfig,
        listings : List(Listing),
        next_id : U64,
    }

    Error : [
        InvalidFeeBps,
        InvalidAccount,
        SameSystemAccount,
        InvalidItemId,
        InvalidPrice,
        InvalidIncrement,
        InvalidBuyout,
        InvalidWindow,
        UnknownCurrency,
        InsufficientFunds,
        Overflow,
        ListingNotFound,
        ListingNotActive,
        NotStarted,
        ListingEnded,
        NotExpired,
        SelfBid,
        BidTooLow,
        ExceedsBuyout,
        BuyoutNotAvailable,
        Unauthorized,
        HasBids,
    ]

    ## Construct an empty auction house bound to an existing Currency.Bank.
    new_house : Currency.Bank, FeeConfig -> Try(House, [InvalidFeeBps, InvalidAccount, SameSystemAccount])
    new_house = |bank, fees| {
        if fees.listing_fee_bps > 10000 or fees.sale_fee_bps > 10000 {
            Err(InvalidFeeBps)
        } else if !non_empty(fees.fee_account) or !non_empty(fees.escrow_account) {
            Err(InvalidAccount)
        } else if fees.fee_account == fees.escrow_account {
            Err(SameSystemAccount)
        } else {
            Ok({
                bank,
                fees,
                listings: [],
                next_id: 1.U64,
            })
        }
    }

    ## Calculate floor(amount * bps / 10000) and remaining net proceeds without overflow.
    calc_fee_split : U64, U64 -> Try(FeeSplit, [InvalidFeeBps])
    calc_fee_split = |gross, bps| {
        match Currency.checked_mul_bps(gross, bps) {
            Err(InvalidBasisPoints) => Err(InvalidFeeBps)
            Ok(fee) => Ok({ gross, fee, net: gross - fee })
        }
    }

    ## Compute the minimum acceptable next bid for a listing.
    minimum_next_bid : Listing -> Try(U64, [Overflow])
    minimum_next_bid = |listing| {
        if listing.high_bid == 0 {
            Ok(listing.start_price)
        } else {
            Currency.checked_add(listing.high_bid, listing.min_increment)
        }
    }

    ## Compute the automatic outbid refund record for the current high bidder.
    calc_outbid_refund : Listing -> Refund
    calc_outbid_refund = |listing| {
        { bidder: listing.high_bidder, currency: listing.currency, amount: listing.high_bid }
    }

    ## Current display/search price: high_bid if any bid exists, else start_price.
    effective_price : Listing -> U64
    effective_price = |listing| {
        if listing.high_bid > 0 { listing.high_bid } else { listing.start_price }
    }

    ## Look up a listing by ID.
    get_listing : House, U64 -> Try(Listing, [ListingNotFound])
    get_listing = |house, id| {
        List.fold(house.listings, Err(ListingNotFound), |acc, item| match acc {
            Ok(_) => acc
            Err(_) => if item.id == id { Ok(item) } else { acc }
        })
    }

    ## Create a new timed listing and collect listing_fee_bps on start_price.
    create_listing : House, CreateParams -> Try({ house : House, listing : Listing }, Error)
    create_listing = |house, params| {
        if !non_empty(params.seller) or is_system_account(house.fees, params.seller) {
            Err(InvalidAccount)
        } else if !non_empty(params.item_id) {
            Err(InvalidItemId)
        } else if !Currency.has_currency(house.bank, params.currency) {
            Err(UnknownCurrency)
        } else if params.start_price == 0 {
            Err(InvalidPrice)
        } else if params.min_increment == 0 {
            Err(InvalidIncrement)
        } else if params.buyout_price != 0 and params.buyout_price < params.start_price {
            Err(InvalidBuyout)
        } else if params.ends_at <= params.starts_at {
            Err(InvalidWindow)
        } else {
            match calc_fee_split(params.start_price, house.fees.listing_fee_bps) {
                Err(InvalidFeeBps) => Err(InvalidFeeBps)
                Ok(split) => match Currency.checked_add(house.next_id, 1) {
                    Err(Overflow) => Err(Overflow)
                    Ok(next_id) => {
                        memo = "auction:list:${U64.to_str(house.next_id)}"
                        fee_res = transfer_if_positive(house.bank, params.currency, params.seller, house.fees.fee_account, split.fee, memo)
                        match fee_res {
                            Err(e) => Err(e)
                            Ok(bank) => {
                                listing : Listing
                                listing = {
                                    id: house.next_id,
                                    seller: params.seller,
                                    item_id: params.item_id,
                                    tags: params.tags,
                                    currency: params.currency,
                                    start_price: params.start_price,
                                    min_increment: params.min_increment,
                                    buyout_price: params.buyout_price,
                                    starts_at: params.starts_at,
                                    ends_at: params.ends_at,
                                    listing_fee_paid: split.fee,
                                    high_bidder: "",
                                    high_bid: 0.U64,
                                    status: Active,
                                }
                                Ok({
                                    house: {
                                        ..house,
                                        bank,
                                        listings: List.append(house.listings, listing),
                                        next_id,
                                    },
                                    listing,
                                })
                            }
                        }
                    }
                }
            }
        }
    }

    ## Place a bid on an active listing at timestamp `now`.
    ## Automatically refunds the previous high bidder from escrow and escrows the new bid.
    ## Bids >= buyout_price are rejected with ExceedsBuyout so buyout vs bid races stay deterministic.
    place_bid : House, U64, Str, U64, U64 -> Try(BidOutcome, Error)
    place_bid = |house, listing_id, bidder, amount, now| {
        match get_listing(house, listing_id) {
            Err(ListingNotFound) => Err(ListingNotFound)
            Ok(listing) => {
                if listing.status != Active {
                    Err(ListingNotActive)
                } else if now < listing.starts_at {
                    Err(NotStarted)
                } else if now >= listing.ends_at {
                    Err(ListingEnded)
                } else if !non_empty(bidder) or is_system_account(house.fees, bidder) {
                    Err(InvalidAccount)
                } else if bidder == listing.seller {
                    Err(SelfBid)
                } else if listing.buyout_price > 0 and amount >= listing.buyout_price {
                    Err(ExceedsBuyout)
                } else {
                    match minimum_next_bid(listing) {
                        Err(Overflow) => Err(Overflow)
                        Ok(min_bid) => {
                            if amount < min_bid {
                                Err(BidTooLow)
                            } else {
                                refund = calc_outbid_refund(listing)
                                refund_memo = "auction:refund:${U64.to_str(listing.id)}"
                                bid_memo = "auction:bid:${U64.to_str(listing.id)}"
                                # Refund the prior bidder before escrowing so a bidder raising their
                                # own bid can reuse their escrowed funds; pure return keeps failure atomic.
                                after_refund = transfer_if_positive(
                                    house.bank,
                                    listing.currency,
                                    house.fees.escrow_account,
                                    refund.bidder,
                                    refund.amount,
                                    refund_memo,
                                )
                                match after_refund {
                                    Err(e) => Err(e)
                                    Ok(bank_after_refund) => {
                                        after_escrow = transfer_if_positive(
                                            bank_after_refund,
                                            listing.currency,
                                            bidder,
                                            house.fees.escrow_account,
                                            amount,
                                            bid_memo,
                                        )
                                        match after_escrow {
                                            Err(e) => Err(e)
                                            Ok(bank) => {
                                                updated = {
                                                    ..listing,
                                                    high_bidder: bidder,
                                                    high_bid: amount,
                                                }
                                                Ok({
                                                    house: {
                                                        ..house,
                                                        bank,
                                                        listings: replace_listing(house.listings, updated),
                                                    },
                                                    listing: updated,
                                                    escrowed: amount,
                                                    refund,
                                                })
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    ## Immediately purchase an active listing at its buyout price.
    ## Refunds any existing high bidder from escrow, pays sale_fee_bps to fee_account,
    ## and pays net proceeds to seller. Subsequent bids or buyouts fail with ListingNotActive.
    buyout : House, U64, Str, U64 -> Try(Settlement, Error)
    buyout = |house, listing_id, buyer, now| {
        match get_listing(house, listing_id) {
            Err(ListingNotFound) => Err(ListingNotFound)
            Ok(listing) => {
                if listing.status != Active {
                    Err(ListingNotActive)
                } else if listing.buyout_price == 0 {
                    Err(BuyoutNotAvailable)
                } else if now < listing.starts_at {
                    Err(NotStarted)
                } else if now >= listing.ends_at {
                    Err(ListingEnded)
                } else if !non_empty(buyer) or is_system_account(house.fees, buyer) {
                    Err(InvalidAccount)
                } else if buyer == listing.seller {
                    Err(SelfBid)
                } else {
                    match calc_fee_split(listing.buyout_price, house.fees.sale_fee_bps) {
                        Err(InvalidFeeBps) => Err(InvalidFeeBps)
                        Ok(split) => {
                            refund = calc_outbid_refund(listing)
                            refund_memo = "auction:refund:${U64.to_str(listing.id)}"
                            seller_memo = "auction:buyout:${U64.to_str(listing.id)}"
                            fee_memo = "auction:fee:${U64.to_str(listing.id)}"
                            after_refund = transfer_if_positive(
                                house.bank,
                                listing.currency,
                                house.fees.escrow_account,
                                refund.bidder,
                                refund.amount,
                                refund_memo,
                            )
                            match after_refund {
                                Err(e) => Err(e)
                                Ok(bank_r) => {
                                    after_seller = transfer_if_positive(
                                        bank_r,
                                        listing.currency,
                                        buyer,
                                        listing.seller,
                                        split.net,
                                        seller_memo,
                                    )
                                    match after_seller {
                                        Err(e) => Err(e)
                                        Ok(bank_s) => {
                                            after_fee = transfer_if_positive(
                                                bank_s,
                                                listing.currency,
                                                buyer,
                                                house.fees.fee_account,
                                                split.fee,
                                                fee_memo,
                                            )
                                            match after_fee {
                                                Err(e) => Err(e)
                                                Ok(bank) => {
                                                    updated = {
                                                        ..listing,
                                                        high_bidder: buyer,
                                                        high_bid: listing.buyout_price,
                                                        status: Buyout,
                                                    }
                                                    Ok({
                                                        house: {
                                                            ..house,
                                                            bank,
                                                            listings: replace_listing(house.listings, updated),
                                                        },
                                                        listing: updated,
                                                        sale_price: listing.buyout_price,
                                                        sale_fee: split.fee,
                                                        seller_proceeds: split.net,
                                                        winner: buyer,
                                                    })
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    ## Settle an active listing whose window has expired (now >= ends_at).
    ## Marks ExpiredUnsold with no payouts if there were no bids; otherwise releases
    ## escrowed high_bid into sale_fee (fee_account) and seller_proceeds (seller).
    settle_expired : House, U64, U64 -> Try(Settlement, Error)
    settle_expired = |house, listing_id, now| {
        match get_listing(house, listing_id) {
            Err(ListingNotFound) => Err(ListingNotFound)
            Ok(listing) => {
                if listing.status != Active {
                    Err(ListingNotActive)
                } else if now < listing.ends_at {
                    Err(NotExpired)
                } else if listing.high_bid == 0 {
                    updated = { ..listing, status: ExpiredUnsold }
                    Ok({
                        house: {
                            ..house,
                            listings: replace_listing(house.listings, updated),
                        },
                        listing: updated,
                        sale_price: 0.U64,
                        sale_fee: 0.U64,
                        seller_proceeds: 0.U64,
                        winner: "",
                    })
                } else {
                    match calc_fee_split(listing.high_bid, house.fees.sale_fee_bps) {
                        Err(InvalidFeeBps) => Err(InvalidFeeBps)
                        Ok(split) => {
                            seller_memo = "auction:settle:${U64.to_str(listing.id)}"
                            fee_memo = "auction:fee:${U64.to_str(listing.id)}"
                            after_seller = transfer_if_positive(
                                house.bank,
                                listing.currency,
                                house.fees.escrow_account,
                                listing.seller,
                                split.net,
                                seller_memo,
                            )
                            match after_seller {
                                Err(e) => Err(e)
                                Ok(bank_s) => {
                                    after_fee = transfer_if_positive(
                                        bank_s,
                                        listing.currency,
                                        house.fees.escrow_account,
                                        house.fees.fee_account,
                                        split.fee,
                                        fee_memo,
                                    )
                                    match after_fee {
                                        Err(e) => Err(e)
                                        Ok(bank) => {
                                            updated = { ..listing, status: Sold }
                                            Ok({
                                                house: {
                                                    ..house,
                                                    bank,
                                                    listings: replace_listing(house.listings, updated),
                                                },
                                                listing: updated,
                                                sale_price: listing.high_bid,
                                                sale_fee: split.fee,
                                                seller_proceeds: split.net,
                                                winner: listing.high_bidder,
                                            })
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    ## Cancel an active listing with zero bids. Only the seller may cancel.
    cancel_listing : House, U64, Str -> Try(House, Error)
    cancel_listing = |house, listing_id, caller| {
        match get_listing(house, listing_id) {
            Err(ListingNotFound) => Err(ListingNotFound)
            Ok(listing) => {
                if listing.status != Active {
                    Err(ListingNotActive)
                } else if caller != listing.seller {
                    Err(Unauthorized)
                } else if listing.high_bid > 0 {
                    Err(HasBids)
                } else {
                    updated = { ..listing, status: Cancelled }
                    Ok({ ..house, listings: replace_listing(house.listings, updated) })
                }
            }
        }
    }

    ## Deterministically search and filter listings by tag, currency, max price, and active status.
    ## Results are ordered by (effective_price ASC, ends_at ASC, id ASC).
    search : House, Filter -> List(Listing)
    search = |house, filter| {
        matches = List.keep_if(house.listings, |listing| matches_filter(listing, filter))
        sort_listings(matches)
    }

    ## Same as `search`, additionally restricting to listings open at timestamp `now`
    ## (status == Active and starts_at <= now < ends_at).
    search_open_at : House, Filter, U64 -> List(Listing)
    search_open_at = |house, filter, now| {
        matches = List.keep_if(house.listings, |listing| {
            is_open_at(listing, now) and
                matches_filter(listing, { ..filter, only_active: Bool.True })
        })
        sort_listings(matches)
    }

    ## Return Bool.True when the listing is currently in the Active status.
    is_active : Listing -> Bool
    is_active = |listing| listing.status == Active

    ## Return Bool.True when at least one bid has been placed on the listing.
    has_bids : Listing -> Bool
    has_bids = |listing| listing.high_bid > 0

    ## Return Bool.True when the listing defines an instant buyout price.
    has_buyout : Listing -> Bool
    has_buyout = |listing| listing.buyout_price > 0

    ## Return Bool.True when the listing is Active and open at timestamp `now`
    ## (starts_at <= now < ends_at).
    is_open_at : Listing, U64 -> Bool
    is_open_at = |listing, now| {
        listing.status == Active and listing.starts_at <= now and now < listing.ends_at
    }

    ## Return remaining time units before `ends_at` when open at `now`, or 0 otherwise.
    time_remaining : Listing, U64 -> U64
    time_remaining = |listing, now| {
        if is_open_at(listing, now) {
            listing.ends_at - now
        } else {
            0.U64
        }
    }

    ## Count currently Active listings in the auction house.
    active_count : House -> U64
    active_count = |house| {
        List.fold(house.listings, 0.U64, |acc, listing| {
            if listing.status == Active { acc + 1 } else { acc }
        })
    }

    ## Return all listings created by `seller`, deterministically sorted.
    seller_listings : House, Str -> List(Listing)
    seller_listings = |house, seller| {
        matches = List.keep_if(house.listings, |listing| listing.seller == seller)
        sort_listings(matches)
    }
}

non_empty : Str -> Bool
non_empty = |text| Str.count_utf8_bytes(text) > 0

is_system_account : Auction.FeeConfig, Str -> Bool
is_system_account = |fees, account| account == fees.fee_account or account == fees.escrow_account

transfer_if_positive : Currency.Bank, Str, Str, Str, U64, Str -> Try(Currency.Bank, Auction.Error)
transfer_if_positive = |bank, currency, from_acc, to_acc, amount, memo| {
    if amount == 0 {
        Ok(bank)
    } else {
        match Currency.transfer(bank, currency, from_acc, to_acc, amount, memo) {
            Ok(nb) => Ok(nb)
            Err(UnknownCurrency) => Err(UnknownCurrency)
            Err(InsufficientFunds) => Err(InsufficientFunds)
            Err(Overflow) => Err(Overflow)
            Err(InvalidAccount) => Err(InvalidAccount)
            Err(SelfTransfer) => Err(InvalidAccount)
            Err(ZeroAmount) => Ok(bank)
        }
    }
}

replace_listing : List(Auction.Listing), Auction.Listing -> List(Auction.Listing)
replace_listing = |listings, updated| {
    List.map(listings, |item| if item.id == updated.id { updated } else { item })
}

matches_filter : Auction.Listing, Auction.Filter -> Bool
matches_filter = |listing, filter| {
    active_ok = if filter.only_active { listing.status == Active } else { Bool.True }
    currency_ok = if filter.currency == "" { Bool.True } else { listing.currency == filter.currency }
    tag_ok = if filter.tag == "" { Bool.True } else { List.any(listing.tags, |t| t == filter.tag) }
    price_ok = if filter.max_price == 0 { Bool.True } else { Auction.effective_price(listing) <= filter.max_price }
    active_ok and currency_ok and tag_ok and price_ok
}

listing_precedes : Auction.Listing, Auction.Listing -> Bool
listing_precedes = |a, b| {
    pa = Auction.effective_price(a)
    pb = Auction.effective_price(b)
    if pa != pb {
        pa < pb
    } else if a.ends_at != b.ends_at {
        a.ends_at < b.ends_at
    } else {
        a.id < b.id
    }
}

sort_listings : List(Auction.Listing) -> List(Auction.Listing)
sort_listings = |items| {
    List.fold(items, [], |sorted, item| insert_sorted(sorted, item))
}

insert_sorted : List(Auction.Listing), Auction.Listing -> List(Auction.Listing)
insert_sorted = |sorted, item| {
    res = List.fold(sorted, { inserted: Bool.False, out: [] }, |acc, cur| {
        if !acc.inserted and listing_precedes(item, cur) {
            { inserted: Bool.True, out: List.append(List.append(acc.out, item), cur) }
        } else {
            { inserted: acc.inserted, out: List.append(acc.out, cur) }
        }
    })
    if res.inserted {
        res.out
    } else {
        List.append(res.out, item)
    }
}

expect match Auction.calc_fee_split(1000.U64, 500.U64) {
    Ok(split) => split.gross == 1000 and split.fee == 50 and split.net == 950
    Err(_) => Bool.False
}

expect match Auction.calc_fee_split(1000.U64, 10001.U64) {
    Err(InvalidFeeConfig) => Bool.True
    _ => Bool.False
}

expect {
    fees = {
        listing_fee_bps: 100.U64,
        sale_fee_bps: 500.U64,
        fee_account: "house_fees",
        escrow_account: "house_escrow",
    }
    match Currency.register_currency(Currency.empty, { code: "GOLD", decimals: 0, symbol: "G" }) {
        Err(_) => Bool.False
        Ok(b1) => match Currency.mint(b1, "GOLD", "seller", 500.U64, "seed") {
            Err(_) => Bool.False
            Ok(b2) => match Currency.mint(b2, "GOLD", "bidder_a", 1000.U64, "seed") {
                Err(_) => Bool.False
                Ok(b3) => match Auction.new_house(b3, fees) {
                    Err(_) => Bool.False
                    Ok(h0) => {
                        params = {
                            seller: "seller",
                            item_id: "sword_01",
                            tags: ["weapon", "rare"],
                            currency: "GOLD",
                            start_price: 100.U64,
                            min_increment: 10.U64,
                            buyout_price: 300.U64,
                            starts_at: 10.U64,
                            ends_at: 50.U64,
                        }
                        match Auction.create_listing(h0, params) {
                            Err(_) => Bool.False
                            Ok(created) => {
                                l = created.listing
                                open_ok = Auction.is_active(l) and
                                    !Auction.has_bids(l) and
                                    Auction.has_buyout(l) and
                                    Auction.is_open_at(l, 20.U64) and
                                    !Auction.is_open_at(l, 50.U64) and
                                    Auction.time_remaining(l, 20.U64) == 30.U64 and
                                    Auction.time_remaining(l, 55.U64) == 0.U64 and
                                    Auction.active_count(created.house) == 1.U64 and
                                    List.len(Auction.seller_listings(created.house, "seller")) == 1
                                match Auction.place_bid(created.house, l.id, "bidder_a", 100.U64, 25.U64) {
                                    Err(_) => Bool.False
                                    Ok(bid_res) => open_ok and Auction.has_bids(bid_res.listing) and bid_res.listing.high_bid == 100.U64
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

expect {
    fees = {
        listing_fee_bps: 0.U64,
        sale_fee_bps: 0.U64,
        fee_account: "fees",
        escrow_account: "escrow",
    }
    match Currency.register_currency(Currency.empty, { code: "GOLD", decimals: 0, symbol: "G" }) {
        Err(_) => Bool.False
        Ok(b1) => match Auction.new_house(b1, fees) {
            Err(_) => Bool.False
            Ok(h0) => {
                params = {
                    seller: "seller",
                    item_id: "shield_01",
                    tags: ["armor"],
                    currency: "GOLD",
                    start_price: 50.U64,
                    min_increment: 5.U64,
                    buyout_price: 0.U64,
                    starts_at: 0.U64,
                    ends_at: 100.U64,
                }
                match Auction.create_listing(h0, params) {
                    Err(_) => Bool.False
                    Ok(created) => match Auction.cancel_listing(created.house, created.listing.id, "seller") {
                        Err(_) => Bool.False
                        Ok(h1) => !Auction.has_buyout(created.listing) and Auction.active_count(h1) == 0.U64
                    }
                }
            }
        }
    }
}
