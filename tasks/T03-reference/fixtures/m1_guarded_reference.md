# Launch Planning Call for Kaloba Crafts Marketplace

**Summary**

The meeting was a launch planning session for the Kaloba Crafts marketplace, focusing on finalizing the strategy for the soft launch on December 20th. The team discussed and agreed upon key decisions regarding the mobile money provider (PayLink Zambia), the number of pilot sellers (eight), the commission structure (7% for three months, rising to 10%), the delivery scope (Lusaka only), and the return policy (damaged/wrong items within 48 hours of delivery). Significant action items were assigned to Chanda (payments and load testing), Kondwani (financial model and credentials), Bupe (courier call and content calendar), and Mwila (product photos and agreements), with dates adjusted later in the call due to a conflict with Mwila's wedding. Open questions remain regarding the change-of-mind return window and the tax treatment for the platform.

**Key Decisions**

- PayLink Zambia is the only mobile money provider for the launch, supporting MTN and Airtel [11:38]
- Eight pilot sellers will participate in the soft launch on December 20th [14:03]
- Commission is 7% flat for the first three months, rising to 10% thereafter, inclusive of PayLink fees [16:11]
- Seller payouts are held in escrow and released forty-eight hours after confirmed delivery [24:06]
- Delivery is restricted to Lusaka only for the soft launch [29:07]
- The soft launch target date is December 20th, with a checkpoint on Monday the 15th to confirm readiness [59:15]

**My Action Items**

| Task | Due | Exact quote | Time |
| --- | --- | --- | --- |
| Chase PayLink for production credentials once Kondwani sends documents | Not stated | "I'll take that one. I have the relationship with their account manager anyway. Let me chase the production credentials once Kondwani sends me the documents" | 07:05 |
| Ask PayLink for sandbox limit extension for load testing | Not stated | "and in the meantime I'll ask them whether we can get the sandbox extended with the bigger test limits so Chanda can do the load testing" | 07:05 |
| Write and send seller agreement with payout section and plain-language summary to Mwila | Wednesday the third | "Then let me finish the agreement, add the payout section, the commission, the seven then ten, and the sellers' responsibilities on stock, and get it to you by Wednesday the third" | 18:09 |
| Send commission message to all eight sellers | Friday the fifth | "I'll write to all eight, a short message in WhatsApp plus an email for the ones who use it, with the seven percent, the ten percent after three months, the payout schedule, everything. I'll do that by this Friday, the fifth" | 16:37 |
| Set up go-no-go meeting invite for Monday the fifteenth | Today | "I'll set that up, and I'll send the invite today, so that people can block the time" | 43:32 |
| Write and send board one-pager before the board meeting on the twelfth | Not stated | "I'll have it written and sent to the board before the board meeting on the twelfth" | 48:22 |

**Others' Action Items**

| Owner | Task | Due | Exact quote | Time |
| --- | --- | --- | --- | --- |
| Chanda | Build idempotent handling for webhooks and payouts, including fallback status checks | Wednesday the tenth | "Can I put you down for the webhook and payout handling, all of it, done and tested by Wednesday the tenth? ... Wednesday the tenth. Yeah, that's doable. Okay, yes. I'll own that, the callbacks and the payouts, both. Wednesday the tenth." | 05:55 |
| Chanda | Run load test with 200 simultaneous checkouts once sandbox limits are raised | Before launch (no fixed date) | "Chanda, would you be willing to run a proper load test once we have the higher limit? Something like two hundred simultaneous checkouts, and tell us what breaks? ... I don't want to promise a date until I see the new limits." | 08:04 |
| Kondwani | Redo financial model with correct PayLink fees and daily batching scenario | Tuesday the ninth | "Would you be able to update the model, correct PayLink fees, the daily batching scenario, and send the whole team the new version? ... Tuesday the ninth. I can do it sooner, but I want to wait until the bank letter arrives so I'm sure about the settlement terms." | 10:24 |
| Kondwani | Own credentials pack (signed agreement, bank letter) for PayLink live keys | Not stated | "Kondwani, can you own the whole credentials pack, then? Read the agreement, sign it, get the bank letter, and send everything to me so that I can submit to PayLink and chase the live keys." | 49:38 |
| Bupe | Call courier vendor (Memory) for rate card, API docs, and coverage zones | Thursday the fourth | "Bupe, would you take the courier vendor call instead? ... Can you do it before Thursday the fourth, so Chanda sees the API docs before he finishes the payout work? ... Thursday the fourth, yes. I'll call Memory tomorrow. I'll own it, and I'll send everything to both of them by Thursday." | 36:04 |
| Bupe | Send content calendar to everyone | Monday the eighth | "When do you need it? Monday? ... Monday the eighth is realistic. I'll send it to the group on Monday the eighth." | 39:51 |
| Mwila | Take printed agreements to sellers during visits | During seller visits (starting Thursday the eleventh) | "Mwila, you'll be printing and walking these to people and getting signatures, right? ... Mwila, you have the photos and the catalogue sheet for all eight sellers by Thursday the eleventh, and you'll take the printed agreements to the sellers on the same visits." | 56:09 |

**Open Questions**

- Return window for change-of-mind returns (3 days, 7 days, or none) [33:24]
- Tax treatment of sellers' sales and platform commission [51:52]

**Discussion Highlights**

- **Weather:** Heavy rain caused technical difficulties, including a dropped connection and power flickers, but the team managed to stay on track.
- **Payments:** Agreed on PayLink Zambia as the sole provider for the pilot, supporting MTN and Airtel. Addressed the risk of duplicate callbacks by implementing idempotent handling and a fallback status check.
- **Sellers:** Increased pilot seller count from five to eight to ensure a fuller marketplace feel, with a waiting list for additional applicants.
- **Commission:** Settled on a 7% flat rate for the first three months, rising to 10%, inclusive of PayLink fees, to maintain profitability while being competitive.
- **Delivery:** Restricted to Lusaka only for the pilot to avoid logistical complexities and escrow timing issues with intercity delivery.
- **Returns:** Agreed that damaged or wrong items can be returned within 48 hours of delivery (escrow window). Change-of-mind returns remain unresolved.
- **Marketing:** Bupe will create a content calendar starting Monday the 15th, focusing on seller-led promotion via WhatsApp and Facebook. Paid ads capped at 2,000 Kwacha.
- **Timeline:** Soft launch target is December 20th, contingent on a "go/no-go" checkpoint on Monday the 15th. Several action item deadlines were pushed back due to Mwila's wedding conflict.

**🔧 Corrected by transcript check**

- Me: "Write and send board one-pager before the board meeting on the twelfth" due date "Before December 12" removed (not said in the transcript)
- Kondwani: "Own credentials pack (signed agreement, bank letter) for PayLink live keys" due date "As soon as documents are ready" removed (not said in the transcript)