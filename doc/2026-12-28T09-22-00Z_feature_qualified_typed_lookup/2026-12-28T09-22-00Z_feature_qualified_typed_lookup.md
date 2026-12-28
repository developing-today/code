# Typed search in a chosen namespace

#32434 and #32497 give bare spellings local scope and a qualified spelling
one exact home. The private federation lookup verifies those names. The
typed publication lookup takes an exact namespace ID. A host joining the
two separately can lose the spelling, mirror registration or local alias
while verifying the publication and its dependencies.

Add one private lookup combining name and home verification with the
existing typed search. Keep current reader eligibility, the chosen home,
the signed claim and any pin fixed through asynchronous evidence reads.
Recheck the binding before returning. Do not invoke global ranking or
fall back to a different home. Open no external route.

Verify using two homes with the same spelling and different publications,
a local historical binding, independent closure evidence, and withdrawal
or eligibility changes while verification is in progress.
