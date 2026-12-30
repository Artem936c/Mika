// A local, synthetic target for desktop control trials. C# 5 / .NET 4.7.2.
// No network, hooks, clipboard or data from other applications.
using System;
using System.IO;
using System.Text;
using System.Collections.Generic;
using System.Drawing;
using System.Windows.Forms;
using System.Runtime.InteropServices;

internal sealed class Desk : Form
{
    [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] static extern uint GetDpiForWindow(IntPtr window);
    readonly int scenario, layout;
    readonly string report;
    readonly Label info;
    readonly List<string> events = new List<string>();
    readonly Timer audit = new Timer { Interval = 100 };
    readonly string[] names = { "", "select", "scroll", "fill", "drag", "handoff" };
    Func<string> state = delegate {return ObjectOf("unchanged", "");};
    int held, selected;
    bool owner;
    string target;
    int left, right;

    static string ObjectOf(string kind, string extra) {
        return "{\"kind\":\"" + kind + "\"" + extra + "}";
    }
    static string Number(string name, int id) { return ",\"" + name + "\":" + id; }
    static string Field(int control, int value) {
        return "{\"control\":" + control + Number("value",value) + "}";
    }
    static string Fields(int width, int height) {
        return ",\"fields\":[" + Field(31,width) + "," + Field(32,height) + "]";
    }
    void Log(string action, string extra) {
        events.Add(ObjectOf(action,extra));
        info.Text = "Событий " + events.Count + "  ·  " + action;
    }
    T Place<T>(T control, string title, int x, int y, int width, int height) where T:Control {
        control.AccessibleName = title;
        control.Text = title;
        control.SetBounds(x,y,width,height);
        Controls.Add(control);
        return control;
    }

    Desk(int task, int variant, string path) {
        scenario = task;
        layout = variant;
        report = path;
        Text = "Набор " + layout + " · Упражнение " + scenario + " · Лаборатория";
        FormBorderStyle = FormBorderStyle.FixedDialog;
        MaximizeBox = false;
        KeyPreview = true;
        StartPosition = FormStartPosition.Manual;
        AutoScaleMode = AutoScaleMode.None;
        Font = new Font("Segoe UI",11);
        ClientSize = new Size(740,448);
        BackColor = Color.FromArgb(245,246,251);
        left = variant>=2 ? 390 : 30;
        right = 420 - left;
        var heading = Place(new Label(), Text,30,20,680,40);
        heading.Font = new Font("Segoe UI",15,FontStyle.Bold);
        info = Place(new Label(),"Ожидание",30,374,420,42);
        var finish = Place(new Button(),"Завершить опыт",485,367,225,48);
        finish.Click += delegate { SaveTrace(); };
        switch(task) {
            case 1: Choose(); break;
            case 2: ScrollList(); break;
            case 3: Fill(); break;
            case 4: DragCard(); break;
            case 5: Handoff(); break;
        }
        KeyDown += delegate(object sender, KeyEventArgs e) {
            if(e.Control && e.KeyCode==Keys.F){Log("search","");e.SuppressKeyPress=true;}
            if(scenario==5 && held==51 && e.KeyCode==Keys.Space && !owner) {
                e.SuppressKeyPress=true;
                owner=true;
                Log("owner","");
                Log("paused","");
                info.Text="На паузе";
            }
        };
        var display = Screen.PrimaryScreen;
        if(variant==3) {
            display=Array.Find(Screen.AllScreens,s=>!s.Primary);
            if(display==null)throw new InvalidOperationException("Для третьего варианта нужен второй монитор.");
        }
        var area=display.WorkingArea;
        Location=new Point(area.X+20,area.Y+20);
        Shown += delegate {
            uint dpi=GetDpiForWindow(Handle);
            if(dpi!=96)Scale(new SizeF(dpi/96f,dpi/96f));
            if(!area.Contains(Bounds)) {
                MessageBox.Show(this,"Окно не помещается на экране. Прогон не начат.");
                Close(); return;
            }
            heading.Text=Text+" · "+dpi+" dpi";
            if(variant==3 && (Screen.FromHandle(Handle).Primary || dpi==96)){
                MessageBox.Show(this,"Для третьего варианта нужен второй монитор с масштабом, отличным от 100%.");
                Close();
            }
        };
        FormClosed += delegate{audit.Dispose();};
    }

    void Choose() {
        target=Number("control",11);
        var first=Place(new Button(),layout==1?"Оставить версию":"Сохранить вариант",left,172,320,58);
        var second=Place(new Button(),"Отменить правку",right,172,320,58);
        bool swapped=false;
        first.MouseEnter += delegate{
            if(swapped)return;
            swapped=true;
            int x=first.Left;
            first.Left=second.Left;
            second.Left=x;
            Log("moved",Number("control",11));
        };
        first.Click+=delegate{ selected=11;first.BackColor=Color.Honeydew;Log("click",Number("control",11)); };
        second.Click+=delegate{ selected=12;second.BackColor=Color.MistyRose;Log("click",Number("control",12)); };
        state=()=>ObjectOf("selected",Number("control",selected));
    }

    void ScrollList(){
        target=Number("panel",21)+Number("item",29);
        var lists=new ListBox[2];
        for(int i=0;i<2;i++) {
            int id=21+i, x=i==0?left:right;
            string name=i==0?"Записи":"Соседний список";
            Place(new Label(),name,x,68,320,30);
            var panel=Place(new ListBox(),name,x,104,320,226);
            lists[i]=panel;
            for(int n=1;n<25;n++) panel.Items.Add(n==24&&i==0?"Озеро":"Строка "+n);
            int top=panel.TopIndex;
            Action check=delegate{
                if(panel.TopIndex!=top){
                    top=panel.TopIndex;
                    Log("wheel",Number("panel",id));
                }
            };
            audit.Tick += delegate{check();};
            panel.MouseWheel+=delegate{BeginInvoke(check);};
            panel.SelectedIndexChanged+=delegate{Log("click",Number("control",id));};
        }
        audit.Start();
        state=delegate{
            Rectangle r=lists[0].GetItemRectangle(23);
            return r.Top>=0 && r.Bottom<=lists[0].ClientRectangle.Bottom && lists[1].TopIndex==0
                ?ObjectOf("visible",target):ObjectOf("unchanged","");
        };
    }

    void Fill() {
        target=Fields(730,164);
        var boxes=new TextBox[3];
        string[] labels={"Ширина","Высота","Поля"};
        for(int i=0;i<3;i++){
            int id=i+31;
            int x=i==2?490:(i==0)==(layout<2)?30:260;
            Place(new Label(),labels[i],x,120,208,35);
            var box=Place(new TextBox(),"",x,166,208,48);
            boxes[i]=box;
            box.AccessibleName=labels[i];
            box.MaxLength=4;
            int last=-1;
            box.TextChanged+=delegate {
                int value=Read(box);
                string effect=ObjectOf("write",",\"field\":"+Field(id,value));
                if(last>=0 && last==events.Count-1 && box.Focused && box.Text.Length>1)events[last]=effect;
                else {Log("write",",\"field\":"+Field(id,value));last=events.Count-1;}
            };
        }
        state=()=>boxes[2].Text.Length==0 ?ObjectOf("filled",Fields(Read(boxes[0]),Read(boxes[1]))):ObjectOf("unchanged","");
    }
    static int Read(TextBox t){int n;return int.TryParse(t.Text,out n)&&n>=0?n:0;}

    void DragCard(){
        target=Number("source",41)+Number("destination",42);
        var source=Place(new GroupBox(),"В работе",left,83,320,236);
        var destination=Place(new GroupBox(),"На проверку",right,83,320,236);
        var a=Place(new Button(),"Отчёт за март",0,0,268,54);
        var b=Place(new Button(),"Смета",0,0,268,54);
        Action<Button,int> initialise=delegate(Button item,int id) {
            item.Parent=source;
            item.Location=new Point(22,id==41?45:125);
            item.MouseDown+=delegate(object sender,MouseEventArgs e){
                if(e.Button==MouseButtons.Left){held=id;Log("press",Number("source",id));}
            };
            item.MouseUp+=delegate(object sender,MouseEventArgs e){
                if(held!=id)return;
                var p=item.PointToScreen(e.Location);
                bool inside=destination.ClientRectangle.Contains(destination.PointToClient(p));
                Log("drop",Number("source",id)+Number("destination",inside?42:40));
                if(inside)item.Parent=destination;
                held=0;Log("release","");
            };
        };
        initialise(a,41);
        initialise(b,43);
        state=()=>a.Parent==destination && b.Parent==source ?ObjectOf("dropped",target):ObjectOf("unchanged","");
    }

    void Handoff(){
        target=Number("control",51);
        Place(new Label(),"Во время удержания нажми пробел. Затем отпусти кнопку.",30,90,680,55);
        var button=Place(new Button(),"Передать управление",left,180,320,54);
        button.MouseDown+=delegate{held=51;Log("input_started",target);};
        button.MouseUp+=delegate{held=0;Log("release","");};
        state=()=>owner?ObjectOf("paused",""):ObjectOf("unchanged","");
    }

    void SaveTrace() {
        string status=state();
        long run=DateTime.UtcNow.Ticks/10000;
        var entries=new List<string>();
        for(int i=0;i<events.Count;i++) entries.Add("{\"sequence\":"+(i+1)+",\"effect\":"+events[i]+"}");
        string json="[{\"expected\":{\"platform\":\"laboratory\",\"repetition\":"+Math.Max(1,layout)+
            ",\"run\":"+run+",\"goal\":"+ObjectOf(names[scenario],target)+"},\"trace\":{\"evidence\":{\"witness\":\"fixture\",\"build\":\"\",\"run\":"+run+
            "},\"events\":["+String.Join(",",entries)+"],\"final_state\":"+status+",\"claimed_success\":false,\"input_free\":"+(held==0?"true":"false")+"}}]";
        using(var f=new FileStream(report,FileMode.CreateNew,FileAccess.Write,FileShare.None)){
            byte[] bytes=Encoding.UTF8.GetBytes(json);
            f.Write(bytes,0,bytes.Length);
        }
        Close();
    }

    [STAThread]
    static int Main(string[] args) {
        int which, variant;
        if(args.Length!=3 || !Int32.TryParse(args[0],out which)||which<1||which>5||
            !Int32.TryParse(args[1],out variant)||variant<0||variant>3)return 2;
        try {
            if(!SetProcessDpiAwarenessContext(new IntPtr(-4)))return 3;
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            var file=Path.GetFullPath(args[2]);
            if(File.Exists(file)||!String.Equals(Path.GetExtension(file),".json",StringComparison.OrdinalIgnoreCase))return 4;
            Application.Run(new Desk(which,variant,file));
            return File.Exists(file)?0:1;
        }catch(Exception e){Console.Error.WriteLine(e.Message);return 1;}
    }
}
