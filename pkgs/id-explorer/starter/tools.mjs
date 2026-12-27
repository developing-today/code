// The store, both browser editions and the input codec use the same
// definitions. Field order is the order of arguments to the Roc program.
const number = (name, label, example, min, max, digits = 0) =>
  ({ name, label, example, type:"number", min, max, digits });
const time = (name, label, example) => ({ name, label, example, type:"time" });

export const tools = [
  {
    id:"bill-split", title:"Bill Split", verb:"split", audience:"Groups dining together",
    description:"Divide a restaurant bill, tip and leftover cents between friends.",
    heading:"Split a bill", result:"Your split", action:"Split bill",
    fields:[number("bill","Bill before tip ($)","42.50",0,999999.99,2),
      number("people","People","3",1,100), number("tip","Tip (%)","18",0,100)],
  },
  {
    id:"recipe-scaler", title:"Recipe Scaler", verb:"scale", audience:"Home cooks",
    description:"Resize ingredients for a different number of servings. Save a local copy for later.",
    heading:"Resize a recipe", result:"Scaled ingredients", action:"Scale recipe",
    fields:[number("base","Original servings","4",1,1000), number("target","New servings","6",1,1000)],
  },
  {
    id:"unit-price", title:"Unit Price", verb:"compare", audience:"Shoppers",
    description:"Compare two package sizes to see which costs less per unit.",
    heading:"Compare two packages", result:"Better value", action:"Compare prices",
    help:"Use the same unit for both sizes, such as ounces, grams or rolls.",
    note:"Prices display to four decimals. Close matches use the full amounts to choose a winner.",
    fields:[number("priceA","Price A ($)","3.75",0,999999.99,2), number("sizeA","Size A","12",0.001,999999.999,3),
      number("priceB","Price B ($)","6.50",0,999999.99,2), number("sizeB","Size B","24",0.001,999999.999,3)],
  },
  {
    id:"savings-goal", title:"Savings Goal", verb:"plan", audience:"People planning a purchase",
    description:"See what to set aside each week to reach your savings target.",
    heading:"Plan weekly savings", result:"Your weekly plan", action:"Plan deposits",
    note:"Assumes no interest or fees. This calculator never moves money.",
    fields:[number("goal","Goal ($)","500",0.01,999999.99,2), number("saved","Already saved ($)","125",0,999999.99,2),
      number("weeks","Weeks left","8",1,5200)],
  },
  {
    id:"sale-price", title:"Sale Price", verb:"sale", audience:"Shoppers",
    description:"Check the checkout total after a discount and sales tax.",
    heading:"Check a sale price", result:"At checkout", action:"Calculate total",
    note:"Applies the discount first, then estimates tax on the reduced price. Use 0 for no tax.",
    fields:[number("original","Original price ($)","80",0,999999.99,2), number("discount","Discount (%)","25",0,100,2),
      number("tax","Sales tax (%)","5.5",0,100,2)],
  },
  {
    id:"trip-cost", title:"Trip Cost", verb:"trip", audience:"Drivers and passengers",
    description:"Estimate fuel for a trip and split the cost among travelers.",
    heading:"Plan a drive", result:"Your fuel estimate", action:"Estimate fuel",
    help:"Include the return journey in the total miles if you’re driving back.",
    note:"Uses US gallons. Tolls and parking are separate.",
    fields:[number("miles","Total miles","300",0.01,99999.99,2), number("mpg","Miles per gallon","30",0.01,9999.99,2),
      number("fuel","Price per gallon ($)","3.5",0,999.999,3), number("travelers","Travelers","2",1,100)],
  },
  {
    id:"shift-hours", title:"Shift Hours", verb:"shift", audience:"Shift workers",
    description:"Total your work hours across repeated shifts, including overnight shifts and unpaid breaks.",
    heading:"Add up work hours", result:"Time worked", action:"Calculate hours",
    help:"An earlier end time means the next day. Enter the same break for each shift.",
    note:"Uses clock time without time zone or daylight saving adjustments.",
    fields:[time("start","Start time","22:30"),time("end","End time","06:15"),
      number("unpaid","Break (minutes)","30",0,1439),number("count","Identical shifts","4",1,31)],
  },
  {
    id:"paint-plan", title:"Paint Plan", verb:"paint", audience:"Home improvers",
    description:"Estimate how many cans of paint to buy for the area, coats and extra coverage you choose.",
    heading:"Estimate paint", result:"Paint to buy", action:"Estimate cans",
    help:"Enter the area once. Use the same unit for area and coverage, such as square feet or square meters.",
    note:"Check the coverage on the can. Extra paint covers touch-ups and waste.",
    fields:[number("area","Surface area","420",0.01,999999.99,2), number("coats","Coats","2",1,10),
      number("coverage","Coverage per can","350",0.01,999999.99,2), number("extra","Extra (%)","10",0,100)],
  },
];
export const everyday = tools.map(tool=>tool.id);
export const definition = id => tools.find(tool=>tool.id === id);
